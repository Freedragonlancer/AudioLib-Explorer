// app/audiolib-desktop/src/timbre/refresh_tests.rs
//! Match workloads for the isolated software-renderer refresh profile.
use super::*;

impl Controller {
    pub(in crate::controller) fn profile_match_refresh(
        self: &Arc<Self>,
        ui: &AppWindow,
        files: &[AudioFile],
        measure: &mut impl FnMut(&str, &mut dyn FnMut(usize)),
    ) {
        // The software window does not run an event queue. Install the models
        // directly and mark the fixture ready before exercising filter callbacks.
        ui.set_search_workspace_loading(false);
        *self.selected.lock().unwrap() = Some(files[0].clone());
        present_file(ui, &files[0]);
        ui.invoke_timbre_action(0, 0);
        assert!(ui.get_timbre_visible() && !ui.get_background_blocked());
        for n in [Options::default().limit, audiolib_core::timbre::MAX_HITS] {
            let pairs = files[..n]
                .iter()
                .map(|file| {
                    (
                        Hit {
                            id: file.id,
                            stamp: "fixture".into(),
                            rate: 48000,
                            events: 1,
                            representatives: 1,
                            matches: vec![audiolib_core::timbre::Match {
                                ordinal: 1,
                                representative: 1,
                                range: Range {
                                    start: 0,
                                    end: 4800,
                                },
                                score: 0.88,
                                semitones: 0,
                                tone: [0; 8],
                            }],
                        },
                        file.clone(),
                    )
                })
                .collect();
            let matches = tab::Matches::collect(
                self.provider().as_ref(),
                pairs,
                &[],
                true,
                false,
                &AtomicBool::new(false),
            )
            .unwrap();
            {
                let mut session = self.timbre.state.lock().unwrap();
                session.browser = matches;
                session.browser.publish_sidebar(ui);
                session.publish_matches(ui);
            }
            ui.set_timbre_selected(0);
            measure(&format!("tab_switch_{n}"), &mut |i| {
                ui.invoke_timbre_action(if i % 2 == 0 { 39 } else { 0 }, 0);
                assert_eq!(ui.get_timbre_visible(), i % 2 != 0);
            });
            if !ui.get_timbre_visible() {
                ui.invoke_timbre_action(0, 0);
            }
            ui.set_filters_visible(true);
            measure(&format!("match_filter_{n}"), &mut |i| {
                ui.set_match_filter_draft(crate::MatchFilterInput {
                    tags: if i % 2 == 0 {
                        "+metal -indoor".into()
                    } else {
                        "unmatched".into()
                    },
                    ..Default::default()
                });
                ui.invoke_match_filter_applied(false);
                assert_eq!(
                    ui.get_timbre_rows().row_count(),
                    if i % 2 == 0 { n } else { 0 }
                );
            });
            ui.invoke_match_filter_applied(true);
            ui.set_filters_visible(false);
            measure(&format!("match_scroll_{n}"), &mut |i| {
                ui.set_match_list_y(-((i % 20) as f32) * 42.)
            });
            ui.set_timbre_map(true);
            for cluster in [false, true] {
                let nodes = (0..n)
                    .map(|i| {
                        let phi = i as f32 * 2.4;
                        audiolib_core::style::Node {
                            xyz: if cluster {
                                [0.; 3]
                            } else {
                                [
                                    phi.cos() * 0.82,
                                    phi.sin() * 0.82,
                                    (i as f32 / n as f32 * 2. - 1.) * 0.8,
                                ]
                            },
                            neighbors: (1..=4).map(|k| (i + k) % n).collect(),
                        }
                    })
                    .collect();
                self.timbre.state.lock().unwrap().projection =
                    Some(audiolib_core::style::Map { nodes });
                measure(&format!("map_{n}_cluster_{cluster}"), &mut |_| {
                    ui.invoke_timbre_rotate(0.02, 0.01)
                });
                assert_eq!(ui.get_timbre_stars().row_count(), n);
                if !cluster && std::env::var_os("AUDIOLIB_UI_SCALE_SNAPSHOT_DIR").is_some() {
                    let theme = if std::env::var("AUDIOLIB_GUI_BENCHMARK_THEME").as_deref()
                        == Ok("studio")
                    {
                        "studio"
                    } else {
                        "default"
                    };
                    ui.set_timbre_selected(0);
                    crate::ui_scale_tests::save_snapshot(ui, &format!("stars-{theme}-{n}.png"));
                    ui.set_timbre_selected(-1);
                }
            }
            ui.set_timbre_map(false);
            let updates =
                [true, false].map(|value| files[..n].iter().map(|f| (f.id, value)).collect());
            ui.set_match_filter_draft(crate::MatchFilterInput {
                favorites: true,
                tags: "+metal -indoor".into(),
                ..Default::default()
            });
            ui.invoke_match_filter_applied(false);
            measure(&format!("batch_{n}"), &mut |i| {
                self.publish_match_favorites(ui, &updates[i % 2]);
                assert_eq!(
                    ui.get_timbre_rows().row_count(),
                    if i % 2 == 0 { n } else { 0 }
                );
            });
            ui.invoke_match_filter_applied(true);
        }
        ui.invoke_timbre_action(1, 0);
    }
}
