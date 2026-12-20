//! Standalone NanoSearch Rune `WindowSpec` host, background `SearchEngine` lifecycle,
//! async query dispatch, viewport hydration, and appearance synchronization.

use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

use rune::{AnyWindowSpec, AppHandle, AppSpec, WindowSpec};
use shell_search::service::SearchEngine;
use shell_ui::search::{
    NANOSEARCH_DEFAULT_HEIGHT_DIP, NANOSEARCH_DEFAULT_WIDTH_DIP, NanoSearchCallbacks,
    NanoSearchOption, NanoSearchState, handle_search_key_preview, nanosearch_view,
};
use shell_ui::settings_window::PAGE_SEARCH_GENERAL;
use shell_win32::NanoSearchPreferences;

use crate::app::bootstrap::extract_win32_hwnd;
use crate::app::standalone;
use crate::state::ShellRuntime;

use super::actions::{
    copy_result_path, install_or_start_service_elevated, load_quicklook_text, open_result_path,
    open_terminal_at, reveal_result_path, trash_result_path,
};
use super::adapter::build_engine_config;
use super::query::{
    CachedRows, LiveQueryParams, QueryCoordinator, SharedEngine, dispatch_async_query,
    dispatch_load_more_page, request_viewport_hydrate, sync_status_and_requery,
};
use super::scenes::SCENES;

const INDEX_CHANGE_COALESCE_MS: u64 = 120;

#[derive(Clone, PartialEq, Eq)]
struct IndexPrefsFingerprint {
    enabled: bool,
    prefer_ntfs_service: bool,
    index_removable_ntfs: bool,
    match_pinyin_initials: bool,
    excluded_volumes: Vec<String>,
    excluded_patterns: Vec<String>,
    fallback_roots: Vec<String>,
}

impl IndexPrefsFingerprint {
    fn from_prefs(p: &NanoSearchPreferences) -> Self {
        Self {
            enabled: p.enabled,
            prefer_ntfs_service: p.prefer_ntfs_service,
            index_removable_ntfs: p.index_removable_ntfs,
            match_pinyin_initials: p.match_pinyin_initials,
            excluded_volumes: p.excluded_volumes.clone(),
            excluded_patterns: p.excluded_patterns.clone(),
            fallback_roots: p.fallback_roots.clone(),
        }
    }
}

fn bind_engine_change_notifier(runtime: &ShellRuntime, engine: &SearchEngine) {
    let Some(ready_cb) = OnceLock::get(&runtime.search_ready_cb).cloned() else {
        return;
    };
    let pending = Arc::new(AtomicBool::new(false));
    engine.set_on_change(move || {
        if pending.swap(true, Ordering::AcqRel) {
            return;
        }
        let flag = Arc::clone(&pending);
        let cb = Arc::clone(&ready_cb);
        crate::os_services::thread_pool::submit_mta(move || {
            std::thread::sleep(std::time::Duration::from_millis(INDEX_CHANGE_COALESCE_MS));
            flag.store(false, Ordering::Release);
            cb();
        });
    });
}

/// Snapshot loading runs on the joined post-frame bootstrap worker.
pub(crate) fn start_indexing(runtime: &ShellRuntime) {
    let engine = runtime.search_engine.get_or_init(|| {
        SearchEngine::new(build_engine_config(&runtime.search_preferences(), runtime.is_headless))
    });
    bind_engine_change_notifier(runtime, engine);
    let prefs = runtime.search_preferences();
    engine.update_config(build_engine_config(&prefs, runtime.is_headless));
    if prefs.enabled && !runtime.is_headless {
        engine.start_background_indexing();
    }
    if let Some(ready) = OnceLock::get(&runtime.search_ready_cb) {
        ready();
    }
}

pub fn window_spec(runtime: &Arc<ShellRuntime>, visible: bool) -> AnyWindowSpec {
    let prefs = runtime.search_preferences();
    let engine = Arc::clone(&runtime.search_engine);
    if runtime.is_headless {
        start_indexing(runtime);
    }

    let logical = (NANOSEARCH_DEFAULT_WIDTH_DIP, NANOSEARCH_DEFAULT_HEIGHT_DIP);
    let spec = AppSpec {
        scenes: SCENES,
        ..AppSpec::new("NanoSearch", logical, NanoSearchState::default, nanosearch_view)
    };
    let opts = standalone::options(runtime, logical, (720.0, 480.0), visible, 0);

    let tracked_hwnd = Arc::new(AtomicIsize::new(0));
    let query_params = Arc::new(Mutex::new(LiveQueryParams {
        match_case: prefs.match_case_default,
        match_path: prefs.match_path_default,
        ..LiveQueryParams::default()
    }));
    let cached_rows: CachedRows = Arc::new(Mutex::new(Vec::new()));
    let coord = Arc::new(QueryCoordinator::default());

    let mut app = standalone::app(spec)
        .init({
            let rt = Arc::clone(runtime);
            let p = prefs.clone();
            move || NanoSearchState {
                dark: rt.effective_dark_theme(),
                reduce_transparency: rt.effective_reduce_transparency(),
                locale: rt.locale(),
                dpi_scale: rt.current_layout().scale as f32,
                match_case: p.match_case_default,
                match_path: p.match_path_default,
                compact_rows: p.compact_rows,
                inspector_open: p.show_preview_pane,
                ..NanoSearchState::default()
            }
        })
        .on_key_capture(handle_search_key_preview);

    let handle = app.handle();
    let _ = runtime.search_window.set(handle.clone());

    let callbacks = build_callbacks(
        runtime,
        &engine,
        &handle,
        &tracked_hwnd,
        &query_params,
        &cached_rows,
        &coord,
    );
    handle.update(move |st, _| {
        st.callbacks = callbacks;
    });

    register_runtime_hooks(runtime, &engine, &handle, &query_params, &cached_rows, &coord);

    let rt_ready = Arc::downgrade(runtime);
    let hwnd_ready = Arc::clone(&tracked_hwnd);
    let h_ready = handle.clone();
    let qp_ready = Arc::clone(&query_params);
    let rows_ready = Arc::clone(&cached_rows);
    let coord_ready = Arc::clone(&coord);
    let _ = runtime.search_ready_cb.set(Arc::new(move || {
        if hwnd_ready.load(Ordering::Acquire) != 0
            && let Some(rt) = rt_ready.upgrade()
        {
            sync_status_and_requery(
                &rt,
                &rt.search_engine,
                &h_ready,
                &qp_ready,
                &rows_ready,
                &coord_ready,
            );
        }
    }));
    if let Some(eng_now) = OnceLock::get(&engine) {
        bind_engine_change_notifier(runtime, eng_now);
    }

    if !runtime.is_headless {
        let rt_open = Arc::clone(runtime);
        let rt_closed = Arc::clone(runtime);
        let eng_open = Arc::clone(&engine);
        let h_open = handle.clone();
        let hwnd_open = Arc::clone(&tracked_hwnd);
        let hwnd_closed = Arc::clone(&tracked_hwnd);
        let qp_open = Arc::clone(&query_params);
        let rows_open = Arc::clone(&cached_rows);
        let coord_open = Arc::clone(&coord);

        app = app
            .windowless()
            .release_gpu_when_closed()
            .on_window(move |window| {
                if let Some(hwnd) = extract_win32_hwnd(window) {
                    let prev = hwnd_open.swap(hwnd, Ordering::AcqRel);
                    if prev != 0 && prev != hwnd {
                        shell_win32::unregister_own_app_window(prev);
                        rt_open.notify_stage_manager_own_app_closed(prev);
                    }
                    standalone::prepare_window(hwnd);
                    shell_win32::register_own_app_window(
                        hwnd,
                        shell_win32::OwnAppWindowSpec::new(
                            shell_win32::OWN_APP_ID_SEARCH,
                            "NanoSearch",
                        ),
                    );
                    rt_open.request_tracker_refresh(false);
                    rt_open.notify_stage_manager_own_app_shown(hwnd);
                    ensure_indexing_started(&rt_open, &eng_open);
                    sync_status_and_requery(
                        &rt_open,
                        &eng_open,
                        &h_open,
                        &qp_open,
                        &rows_open,
                        &coord_open,
                    );
                }
            })
            .on_window_released(move |_| {
                let prev = hwnd_closed.swap(0, Ordering::AcqRel);
                if prev != 0 {
                    shell_win32::unregister_own_app_window(prev);
                    rt_closed.request_tracker_refresh(false);
                    rt_closed.notify_stage_manager_own_app_closed(prev);
                }
            });
    }

    WindowSpec::from_app("search", app).options(opts).boxed()
}

fn ensure_indexing_started(runtime: &Arc<ShellRuntime>, engine: &SharedEngine) {
    if OnceLock::get(engine).is_none() {
        let rt = Arc::clone(runtime);
        crate::os_services::thread_pool::submit_mta(move || {
            start_indexing(&rt);
        });
    }
}

fn register_runtime_hooks(
    runtime: &Arc<ShellRuntime>,
    engine: &SharedEngine,
    handle: &AppHandle<NanoSearchState>,
    query_params: &Arc<Mutex<LiveQueryParams>>,
    cached_rows: &CachedRows,
    coord: &Arc<QueryCoordinator>,
) {
    let rt_open = Arc::downgrade(runtime);
    let eng_open = Arc::clone(engine);
    let h_open = handle.clone();
    let qp_open = Arc::clone(query_params);
    let rows_open = Arc::clone(cached_rows);
    let coord_open = Arc::clone(coord);
    let _ = runtime.open_search_cb.set(Arc::new(move |initial_query| {
        let Some(rt) = rt_open.upgrade() else {
            return;
        };
        if let Some(q) = initial_query {
            qp_open.lock().unwrap_or_else(|e| e.into_inner()).set_query(q.clone());
            let q_ui = q;
            h_open.update(move |st, _| {
                st.set_query(&q_ui);
                st.dismiss_popups();
            });
        }
        let dark = rt.effective_dark_theme();
        let rt_flag = rt.effective_reduce_transparency();
        let locale = rt.locale();
        let prefs = rt.search_preferences();
        h_open.update(move |st, _| {
            st.dark = dark;
            st.reduce_transparency = rt_flag;
            st.locale = locale;
            st.compact_rows = prefs.compact_rows;
            st.active = true;
        });
        crate::app::standalone::present_own_app_window(&h_open, shell_win32::OWN_APP_ID_SEARCH);
        ensure_indexing_started(&rt, &eng_open);
        sync_status_and_requery(&rt, &eng_open, &h_open, &qp_open, &rows_open, &coord_open);
    }));

    let eng_prefs = Arc::clone(engine);
    let h_prefs = handle.clone();
    let is_headless = runtime.is_headless;
    let last_fp = Arc::new(Mutex::new(IndexPrefsFingerprint::from_prefs(
        &runtime.search_preferences(),
    )));
    let _ = runtime.search_prefs_sync_cb.set(Arc::new(move |prefs| {
        let next_fp = IndexPrefsFingerprint::from_prefs(prefs);
        let index_changed = {
            let mut guard = last_fp.lock().unwrap_or_else(|e| e.into_inner());
            let changed = *guard != next_fp;
            *guard = next_fp;
            changed
        };
        if let Some(engine) = OnceLock::get(&eng_prefs) {
            engine.update_config(build_engine_config(prefs, is_headless));
            if prefs.enabled && !is_headless {
                if index_changed {
                    engine.rebuild_index();
                } else {
                    engine.start_background_indexing();
                }
            }
        }
        let compact = prefs.compact_rows;
        let show_preview = prefs.show_preview_pane;
        h_prefs.update(move |st, _| {
            st.compact_rows = compact;
            st.inspector_open = show_preview;
        });
    }));

    let h_app = handle.clone();
    let _ = runtime
        .search_appearance_sync_cb
        .set(Arc::new(move |dark, rt_flag, locale| {
            h_app.update(move |st, _| {
                st.dark = dark;
                st.reduce_transparency = rt_flag;
                st.locale = locale;
            });
        }));
}

#[allow(clippy::too_many_arguments)]
fn build_callbacks(
    runtime: &Arc<ShellRuntime>,
    engine: &SharedEngine,
    handle: &AppHandle<NanoSearchState>,
    tracked_hwnd: &Arc<AtomicIsize>,
    query_params: &Arc<Mutex<LiveQueryParams>>,
    cached_rows: &CachedRows,
    coord: &Arc<QueryCoordinator>,
) -> NanoSearchCallbacks {
    let mut cbs = NanoSearchCallbacks {
        on_query_change: Some({
            let rt = Arc::clone(runtime);
            let eng = Arc::clone(engine);
            let h = handle.clone();
            let qp = Arc::clone(query_params);
            let rows = Arc::clone(cached_rows);
            let c = Arc::clone(coord);
            Arc::new(move |q: &str| {
                qp.lock().unwrap_or_else(|e| e.into_inner()).set_query(q.to_owned());
                dispatch_async_query(&rt, &eng, &h, &qp, &rows, &c);
            })
        }),
        on_toggle_option: Some({
            let rt = Arc::clone(runtime);
            let eng = Arc::clone(engine);
            let h = handle.clone();
            let qp = Arc::clone(query_params);
            let rows = Arc::clone(cached_rows);
            let c = Arc::clone(coord);
            Arc::new(move |opt, enabled| {
                {
                    let mut g = qp.lock().unwrap_or_else(|e| e.into_inner());
                    match opt {
                        NanoSearchOption::MatchCase => g.match_case = enabled,
                        NanoSearchOption::MatchPath => g.match_path = enabled,
                        NanoSearchOption::UseRegex => g.use_regex = enabled,
                    }
                }
                dispatch_async_query(&rt, &eng, &h, &qp, &rows, &c);
            })
        }),
        on_category_change: Some({
            let rt = Arc::clone(runtime);
            let eng = Arc::clone(engine);
            let h = handle.clone();
            let qp = Arc::clone(query_params);
            let rows = Arc::clone(cached_rows);
            let c = Arc::clone(coord);
            Arc::new(move |cat| {
                qp.lock().unwrap_or_else(|e| e.into_inner()).category = cat;
                dispatch_async_query(&rt, &eng, &h, &qp, &rows, &c);
            })
        }),
        on_sort_change: Some({
            let rt = Arc::clone(runtime);
            let eng = Arc::clone(engine);
            let h = handle.clone();
            let qp = Arc::clone(query_params);
            let rows = Arc::clone(cached_rows);
            let c = Arc::clone(coord);
            Arc::new(move |col, asc| {
                {
                    let mut g = qp.lock().unwrap_or_else(|e| e.into_inner());
                    g.user_sort_override = true;
                    g.sort_by = col;
                    g.sort_asc = asc;
                }
                dispatch_async_query(&rt, &eng, &h, &qp, &rows, &c);
            })
        }),
        ..NanoSearchCallbacks::default()
    };

    bind_row_action_callbacks(&mut cbs, runtime, engine, handle, query_params, cached_rows, coord);
    bind_window_and_service_callbacks(
        &mut cbs,
        runtime,
        engine,
        handle,
        tracked_hwnd,
        query_params,
        cached_rows,
        coord,
    );
    cbs
}

#[allow(clippy::too_many_arguments)]
fn bind_row_action_callbacks(
    cbs: &mut NanoSearchCallbacks,
    runtime: &Arc<ShellRuntime>,
    engine: &SharedEngine,
    handle: &AppHandle<NanoSearchState>,
    query_params: &Arc<Mutex<LiveQueryParams>>,
    cached_rows: &CachedRows,
    coord: &Arc<QueryCoordinator>,
) {
    cbs.on_select_row = Some({
        let h = handle.clone();
        let rows = Arc::clone(cached_rows);
        Arc::new(move |idx| {
            let entry = rows
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .get(idx)
                .cloned();
            if let Some((node_id, path, is_dir)) = entry {
                let h_ui = h.clone();
                crate::os_services::thread_pool::submit_mta(move || {
                    let preview = load_quicklook_text(&path, is_dir);
                    h_ui.update(move |st, _| {
                        if st.selected_row().is_some_and(|r| r.node_id == node_id) {
                            st.quicklook_preview_text = preview;
                        }
                    });
                });
            }
        })
    });

    cbs.on_quicklook_toggle = Some({
        let h = handle.clone();
        let rows = Arc::clone(cached_rows);
        Arc::new(move |open| {
            if !open {
                return;
            }
            let h_read = h.clone();
            let rows_ql = Arc::clone(&rows);
            h.update(move |st, _| {
                st.quicklook_preview_text = None;
                let Some(idx) = st.selected_index else {
                    return;
                };
                let entry = rows_ql
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .get(idx)
                    .cloned();
                if let Some((node_id, path, is_dir)) = entry {
                    let h_ui = h_read.clone();
                    crate::os_services::thread_pool::submit_mta(move || {
                        let preview = load_quicklook_text(&path, is_dir);
                        h_ui.update(move |st, _| {
                            if st.selected_row().is_some_and(|r| r.node_id == node_id) {
                                st.quicklook_preview_text = preview;
                            }
                        });
                    });
                }
            });
        })
    });

    cbs.on_open_row = Some({
        let rt = Arc::clone(runtime);
        let eng = Arc::clone(engine);
        let h = handle.clone();
        let rows = Arc::clone(cached_rows);
        Arc::new(move |idx| {
            let entry = rows
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .get(idx)
                .cloned();
            if let Some((_, path, is_dir)) = entry
                && let Some(engine) = OnceLock::get(&eng)
            {
                open_result_path(&rt, engine, path, is_dir);
                if rt.search_preferences().close_on_open {
                    h.hide();
                }
            }
        })
    });

    cbs.on_reveal_row = Some({
        let rt = Arc::clone(runtime);
        let rows = Arc::clone(cached_rows);
        Arc::new(move |idx| {
            let entry = rows
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .get(idx)
                .cloned();
            if let Some((_, path, is_dir)) = entry {
                reveal_result_path(&rt, path, is_dir);
            }
        })
    });

    cbs.on_copy_path = Some({
        let rows = Arc::clone(cached_rows);
        Arc::new(move |idx| {
            let entry = rows
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .get(idx)
                .cloned();
            if let Some((_, path, _)) = entry {
                copy_result_path(&path.to_string_lossy());
            }
        })
    });

    cbs.on_open_terminal = Some({
        let rows = Arc::clone(cached_rows);
        Arc::new(move |idx| {
            let entry = rows
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .get(idx)
                .cloned();
            if let Some((_, path, is_dir)) = entry {
                open_terminal_at(&path, is_dir);
            }
        })
    });

    cbs.on_trash_row = Some({
        let rt = Arc::clone(runtime);
        let eng = Arc::clone(engine);
        let h = handle.clone();
        let qp = Arc::clone(query_params);
        let rows = Arc::clone(cached_rows);
        let c = Arc::clone(coord);
        Arc::new(move |idx| {
            let entry = rows
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .get(idx)
                .cloned();
            if let Some((_, path, _)) = entry {
                let rt_c = Arc::clone(&rt);
                let eng_c = Arc::clone(&eng);
                let h_c = h.clone();
                let qp_c = Arc::clone(&qp);
                let rows_c = Arc::clone(&rows);
                let c_c = Arc::clone(&c);
                trash_result_path(path, move |ok| {
                    if ok {
                        dispatch_async_query(&rt_c, &eng_c, &h_c, &qp_c, &rows_c, &c_c);
                    }
                });
            }
        })
    });
}

#[allow(clippy::too_many_arguments)]
fn bind_window_and_service_callbacks(
    cbs: &mut NanoSearchCallbacks,
    runtime: &Arc<ShellRuntime>,
    engine: &SharedEngine,
    handle: &AppHandle<NanoSearchState>,
    tracked_hwnd: &Arc<AtomicIsize>,
    query_params: &Arc<Mutex<LiveQueryParams>>,
    cached_rows: &CachedRows,
    coord: &Arc<QueryCoordinator>,
) {
    cbs.on_request_viewport_hydrate = Some({
        let rt = Arc::clone(runtime);
        let eng = Arc::clone(engine);
        let h = handle.clone();
        let rows = Arc::clone(cached_rows);
        let c = Arc::clone(coord);
        Arc::new(move |start, end| {
            request_viewport_hydrate(&rt, &eng, &h, &rows, &c, start, end);
        })
    });

    cbs.on_load_more = Some({
        let rt = Arc::clone(runtime);
        let eng = Arc::clone(engine);
        let h = handle.clone();
        let qp = Arc::clone(query_params);
        let rows = Arc::clone(cached_rows);
        let c = Arc::clone(coord);
        Arc::new(move || {
            dispatch_load_more_page(&rt, &eng, &h, &qp, &rows, &c);
        })
    });

    cbs.on_open_settings = Some({
        let rt = Arc::clone(runtime);
        Arc::new(move || {
            rt.open_settings_page(PAGE_SEARCH_GENERAL);
        })
    });

    cbs.on_upgrade_service = Some({
        let rt = Arc::clone(runtime);
        let eng = Arc::clone(engine);
        let h = handle.clone();
        let qp = Arc::clone(query_params);
        let rows = Arc::clone(cached_rows);
        let c = Arc::clone(coord);
        Arc::new(move || {
            let rt_c = Arc::clone(&rt);
            let eng_c = Arc::clone(&eng);
            let h_c = h.clone();
            let qp_c = Arc::clone(&qp);
            let rows_c = Arc::clone(&rows);
            let c_c = Arc::clone(&c);
            crate::os_services::thread_pool::submit_mta(move || {
                if install_or_start_service_elevated().is_ok() {
                    if let Some(engine) = OnceLock::get(&eng_c) {
                        engine.rebuild_index();
                    }
                    std::thread::sleep(std::time::Duration::from_millis(400));
                    sync_status_and_requery(&rt_c, &eng_c, &h_c, &qp_c, &rows_c, &c_c);
                    rt_c.refresh_settings_window();
                }
            });
        })
    });

    cbs.on_window_close = Some({
        let h = handle.clone();
        Arc::new(move || {
            h.hide();
        })
    });

    cbs.on_window_minimize = Some({
        let hwnd = Arc::clone(tracked_hwnd);
        Arc::new(move || {
            let raw = hwnd.load(Ordering::Acquire);
            if raw != 0 {
                let _ = shell_win32::minimize_window(raw);
            }
        })
    });

    cbs.on_window_maximize = Some({
        let hwnd = Arc::clone(tracked_hwnd);
        Arc::new(move || {
            let raw = hwnd.load(Ordering::Acquire);
            if raw != 0 {
                let _ = shell_win32::maximize_window(raw);
            }
        })
    });
}
