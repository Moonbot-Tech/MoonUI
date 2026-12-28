//! Frame, input and layout regressions for the theme layer's ambient slot.

use crate::{
    AnyElement, AnyView, AnyWindowHandle, App, AppContext as _, Bounds, Context, Element,
    ElementId, Empty, Entity, FocusHandle, GlobalElementId, InspectorElementId,
    InteractiveElement as _, IntoElement, KeyDownEvent, LayoutId, Modifiers, MouseMoveEvent,
    NoAction, ParentElement as _, Pixels, Render, StatefulInteractiveElement as _, Style,
    StyleRefinement, Styled as _, TestAppContext, Window, canvas, deferred, div, point, px, size,
};
use std::{
    any::{TypeId, type_name},
    cell::{Cell, RefCell},
    panic::{AssertUnwindSafe, Location, catch_unwind},
    rc::Rc,
    sync::atomic::Ordering,
    time::Duration,
};

/// Read the marker supplied by the test's window or subtree.
fn active(cx: &App) -> Option<u32> {
    cx.ambient()
        .map(|value| *value.downcast_ref::<u32>().unwrap())
}

/// Open a window with no view state to disturb nested update tests.
fn blank(app: &mut TestAppContext) -> AnyWindowHandle {
    app.add_window(|_, _| Empty).into()
}

/// A normal-return pop would leave the failed callback's rem size in the next handler.
#[test]
fn scoped_rem_restores_after_unwind() {
    let mut app = TestAppContext::single();
    let handle = blank(&mut app);
    app.update_window(handle, |_, window, _| {
        window.set_rem_size(px(14.));
        let mut inside = None;
        let result = catch_unwind(AssertUnwindSafe(|| {
            window.with_rem_override(px(23.), |window| {
                inside = Some(window.rem_size());
                panic!("handler");
            });
        }));
        assert!(result.is_err());
        assert_eq!(inside, Some(px(23.)));
        assert_eq!(window.rem_size(), px(14.), "failed handler leaked rem");
    })
    .unwrap();
}

/// Restoring a suspended stack only on return would drop the caller's rem after a panic.
#[test]
fn suspended_rem_restores_after_unwind() {
    let mut app = TestAppContext::single();
    let handle = blank(&mut app);
    app.update_window(handle, |_, window, _| {
        window.set_rem_size(px(14.));
        window.with_rem_override(px(23.), |window| {
            let mut inside = None;
            let result = catch_unwind(AssertUnwindSafe(|| {
                window.without_rem_overrides(|window| {
                    inside = Some(window.rem_size());
                    panic!("nested dispatch");
                });
            }));
            assert!(result.is_err());
            assert_eq!(inside, Some(px(14.)));
            assert_eq!(
                window.rem_size(),
                px(23.),
                "failed dispatch lost caller rem"
            );
        });
    })
    .unwrap();
}

/// A normal-return pop would leave the inner window's theme active after a panic.
#[test]
fn nested_update_restores_the_outer_value_after_return_error_and_panic() {
    let mut app = TestAppContext::single();
    let a = blank(&mut app);
    let b = blank(&mut app);
    app.update_window(b, |_, window, cx| {
        window.set_ambient(Some(Rc::new(2u32)), cx);
    })
    .unwrap();
    app.update_window(a, |_, window, cx| {
        assert!(window.set_ambient(Some(Rc::new(1u32)), cx));
        assert_eq!(cx.update_window(b, |_, _, cx| active(cx)).unwrap(), Some(2));
        assert_eq!(active(cx), Some(1));
        let result = cx
            .update_window(b, |_, _, cx| Err::<(), _>(active(cx)))
            .unwrap();
        assert_eq!(result, Err(Some(2)));
        assert_eq!(active(cx), Some(1));

        let panic = catch_unwind(AssertUnwindSafe(|| {
            window.with_ambient(Rc::new(3u32), cx, |_, cx| {
                let _ = cx.update_window(b, |_, _, _| panic!("inner update"));
            });
        }));
        assert!(panic.is_err());
        assert_eq!(active(cx), Some(1), "inner frames survived unwind");
        assert!(window.ambient_scope.is_none());
    })
    .unwrap();
    assert_eq!(app.read(active), None);
}

/// Saving the previous value instead of updating suspended frames would revive stale colours.
#[test]
fn setting_the_outer_window_from_an_inner_update_is_visible_on_return() {
    let mut app = TestAppContext::single();
    let a = blank(&mut app);
    let b = blank(&mut app);
    app.update_window(a, |_, outer, cx| {
        outer.set_ambient(Some(Rc::new(1u32)), cx);
        cx.update_window(b, |_, _, cx| {
            assert!(outer.set_ambient(Some(Rc::new(2u32)), cx));
            assert_eq!(active(cx), None);
        })
        .unwrap();
        assert_eq!(active(cx), Some(2), "suspended window kept the old value");
    })
    .unwrap();
}

/// Run an observation on each render without adding a child view.
struct Observe(Box<dyn FnMut(&mut Window, &mut App)>);

impl Render for Observe {
    /// Invoke the observation inside the window's real draw.
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        (self.0)(window, cx);
        Empty
    }
}

/// A setter that invalidates the window or changes a live draw can loop or mix colours.
#[test]
fn setting_a_value_asks_for_no_frame_and_a_drawing_frame_keeps_its_own() {
    let mut app = TestAppContext::single();
    let handle = app
        .add_window(|_, _| {
            Observe(Box::new(|window, cx| {
                if active(cx) == Some(1) {
                    assert!(!window.set_ambient(Some(Rc::new(2u32)), cx));
                    assert_eq!(active(cx), Some(1), "draw changed theme mid-frame");
                }
            }))
        })
        .into();
    let requests = app.test_window(handle).0.lock().frame_requests.clone();
    let before = requests.0.load(Ordering::SeqCst);
    app.update_window(handle, |_, window, cx| {
        assert!(window.set_ambient(Some(Rc::new(1u32)), cx));
        window.draw(cx).clear();
        assert_eq!(active(cx), Some(2));
    })
    .unwrap();
    assert_eq!(
        requests.0.load(Ordering::SeqCst),
        before,
        "setter requested a frame"
    );
}

/// Sampling only at update entry would leave a second draw on the first frame's theme.
#[test]
fn two_draws_in_one_update_resample_the_window_value() {
    let mut app = TestAppContext::single();
    let seen = Rc::new(RefCell::new(Vec::new()));
    let record = seen.clone();
    let handle = app.add_window(|_, _| {
        Observe(Box::new(move |window, cx| {
            record.borrow_mut().push(active(cx));
            if active(cx) == Some(1) {
                window.set_ambient(Some(Rc::new(2u32)), cx);
            }
        }))
    });
    app.update_window(handle.into(), |_, window, cx| {
        seen.borrow_mut().clear();
        window.set_ambient(Some(Rc::new(1u32)), cx);
        window.draw(cx).clear();
        window.draw(cx).clear();
        assert_eq!(
            *seen.borrow(),
            [Some(1), Some(2)],
            "second draw inherited a stale snapshot"
        );
    })
    .unwrap();
}

/// A missing builder frame lets a newly opened window inherit its opener's theme.
#[test]
fn a_window_opened_from_an_overridden_window_builds_and_draws_without_its_value() {
    let mut app = TestAppContext::single();
    let a = blank(&mut app);
    app.update_window(a, |_, window, cx| {
        window.set_ambient(Some(Rc::new(1u32)), cx);
        cx.open_window(Default::default(), |_, cx| {
            assert_eq!(active(cx), None, "builder inherited opener");
            cx.new(|_| {
                Observe(Box::new(|_, cx| {
                    assert_eq!(active(cx), None, "draw inherited opener")
                }))
            })
        })
        .unwrap();
        assert_eq!(active(cx), Some(1));
    })
    .unwrap();
}

/// Starting the first draw with an empty snapshot loses the override installed by the builder.
#[test]
fn the_first_draw_uses_the_value_set_by_its_builder() {
    let mut app = TestAppContext::single();
    let a = blank(&mut app);
    let first = Rc::new(Cell::new(None));
    let record = first.clone();
    app.update_window(a, |_, window, cx| {
        window.set_ambient(Some(Rc::new(1u32)), cx);
        cx.open_window(Default::default(), |window, cx| {
            window.set_ambient(Some(Rc::new(2u32)), cx);
            cx.new(|_| Observe(Box::new(move |_, cx| record.set(active(cx)))))
        })
        .unwrap();
        assert_eq!(first.get(), Some(2), "first draw missed the builder value");
    })
    .unwrap();
}

/// Popping the creation stack before the first draw attributes new entities to the opener.
#[test]
fn first_draw_creation_observers_receive_the_new_window() {
    let mut app = TestAppContext::single();
    let a = blank(&mut app);
    let observed = Rc::new(Cell::new(None));
    let record = observed.clone();
    let _subscription = app.read(|cx| {
        cx.observe_new::<u32>(move |_, window, _| {
            record.set(window.map(|window| window.window_handle()));
        })
    });
    let opened = app
        .update_window(a, |_, _, cx| {
            let mut entity = None;
            cx.open_window(Default::default(), |_, cx| {
                cx.new(|_| {
                    Observe(Box::new(move |_, cx| {
                        entity.get_or_insert_with(|| cx.new(|_| 7u32));
                    }))
                })
            })
            .unwrap()
        })
        .unwrap();
    assert_eq!(
        observed.get(),
        Some(opened.into()),
        "creation went to the wrong window"
    );
}

/// A first-draw creation can outlive its window until the outer update flushes effects.
#[test]
fn closed_first_draw_delivers_creation_once_without_a_window() {
    let mut app = TestAppContext::single();
    let outer = blank(&mut app);
    let seen = Rc::new(RefCell::new(Vec::new()));
    let record = seen.clone();
    let _subscription = app.read(|cx| {
        cx.observe_new::<u32>(move |_, window, cx| {
            record.borrow_mut().push(window.map(|w| w.window_handle()));
            assert!(!cx.current_window_by_entity.contains_key(&cx.entity_id()));
        })
    });
    app.update_window(outer, |_, _, cx| {
        let inner = cx
            .open_window(Default::default(), |_, cx| {
                let mut child = None;
                cx.new(|_| {
                    Observe(Box::new(move |_, cx| {
                        child.get_or_insert_with(|| cx.new(|_| 7u32));
                    }))
                })
            })
            .unwrap();
        cx.update_window(inner.into(), |_, window, _| window.remove_window())
            .unwrap();
    })
    .unwrap();
    assert_eq!(*seen.borrow(), [None]);
}

/// Closing a nested window must not expose the outer window to app-wide close observers.
#[test]
fn closing_from_an_overridden_window_notifies_in_app_context() {
    let mut app = TestAppContext::single();
    let a = blank(&mut app);
    let b = blank(&mut app);
    let observed = Rc::new(Cell::new(None));
    let record = observed.clone();
    let _subscription =
        app.read(|cx| cx.on_window_closed(move |cx, _| record.set(Some(active(cx)))));
    app.update_window(a, |_, window, cx| {
        window.set_ambient(Some(Rc::new(1u32)), cx);
        cx.update_window(b, |_, window, _| window.remove_window())
            .unwrap();
        assert_eq!(
            observed.get(),
            Some(None),
            "close observer inherited outer value"
        );
        assert_eq!(active(cx), Some(1));
    })
    .unwrap();
}

/// A parent which always rebuilds while its child can reuse the previous scene.
struct Cached(Entity<Empty>);

impl Render for Cached {
    /// Render the child through the public view cache.
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().child(AnyView::from(self.0.clone()).cached(StyleRefinement::default()))
    }
}

/// Omitting identity reuses stale colours, while comparing by allocation per draw loses reuse.
#[test]
fn a_cached_view_is_rendered_again_only_when_its_ambient_value_changes() {
    let mut app = TestAppContext::single();
    let handle = app.add_window(|_, cx| Cached(cx.new(|_| Empty)));
    app.update_window(handle.into(), |_, window, cx| {
        cx.set_view_render_tracking(true);
        let first = Rc::new(1u32);
        for value in [first.clone(), first, Rc::new(1u32)] {
            window.set_ambient(Some(value), cx);
            window.draw(cx).clear();
        }
        let counts: std::collections::BTreeMap<_, _> =
            cx.take_view_render_counts().into_iter().collect();
        assert_eq!(
            counts.get(type_name::<Empty>()),
            Some(&2),
            "cache ignored snapshot identity"
        );
        assert_eq!(counts.get(type_name::<Cached>()), Some(&3));
    })
    .unwrap();
}

/// A subtree that sets a distinct ambient marker and rem during each element phase.
struct Scoped(AnyElement);

impl Scoped {
    /// Enter the scope only while the child is on the stack.
    fn enter<R>(
        window: &mut Window,
        cx: &mut App,
        f: impl FnOnce(&mut Window, &mut App) -> R,
    ) -> R {
        window.with_ambient(Rc::new(7u32), cx, |window, cx| {
            window.with_rem_size(Some(px(23.)), |window| f(window, cx))
        })
    }
}

impl IntoElement for Scoped {
    type Element = Self;

    /// Preserve the child as an element across layout, prepaint and paint.
    fn into_element(self) -> Self {
        self
    }
}

impl Element for Scoped {
    type RequestLayoutState = ();
    type PrepaintState = ();

    /// Keep the child's original element identity.
    fn id(&self) -> Option<ElementId> {
        None
    }

    /// The test wrapper has no inspector metadata.
    fn source_location(&self) -> Option<&'static Location<'static>> {
        None
    }

    /// Request the child's layout under the test scope.
    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        (
            Self::enter(window, cx, |window, cx| self.0.request_layout(window, cx)),
            (),
        )
    }

    /// Register the tooltip and deferred draws in the test scope.
    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        Self::enter(window, cx, |window, cx| self.0.prepaint(window, cx));
    }

    /// Register listeners in the test scope.
    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        Self::enter(window, cx, |window, cx| self.0.paint(window, cx));
    }
}

/// Check the inherited style as well as the marker for each delayed draw phase.
fn check_layer(window: &Window, cx: &App, phase: &str) {
    assert_eq!(active(cx), Some(7), "{phase} lost its scope");
    assert_eq!(window.rem_size(), px(23.), "{phase} lost its rem size");
    assert_eq!(
        window.text_style().font_family.as_ref(),
        "Scoped",
        "{phase} lost inherited text"
    );
}

/// Record both phases to rule out a missing popup passing the scope assertions.
fn layer(seen: Rc<Cell<u8>>, prepaint: u8, paint: u8) -> impl IntoElement {
    let before = seen.clone();
    canvas(
        move |_, window, cx| {
            check_layer(window, cx, "prepaint");
            before.set(before.get() | prepaint);
        },
        move |_, _, window, cx| {
            check_layer(window, cx, "paint");
            seen.set(seen.get() | paint);
        },
    )
    .size(px(20.))
}

/// A real GPUI tooltip view, rendered only after the hover timer fires.
struct Tip(Rc<Cell<u8>>);

impl Render for Tip {
    /// Check the layout phase before the tooltip reaches prepaint.
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        check_layer(window, cx, "tooltip layout");
        layer(self.0.clone(), 4, 8)
    }
}

/// A scoped trigger and nested popup next to an unscoped sibling.
struct Layers(Rc<Cell<u8>>);

impl Render for Layers {
    /// Put the inherited text style outside both delayed elements.
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let seen = self.0.clone();
        let scoped = div()
            .font_family("Scoped")
            .child(
                div()
                    .id("target")
                    .size(px(50.))
                    .tooltip(move |_, cx| cx.new(|_| Tip(seen.clone())).into()),
            )
            .child(deferred(deferred(layer(self.0.clone(), 1, 2))));
        div()
            .size_full()
            .child(Scoped(scoped.into_any_element()))
            .child(canvas(
                |_, _, cx| assert_eq!(active(cx), None),
                |_, _, _, cx| assert_eq!(active(cx), None),
            ))
    }
}

/// Omitting scope capture on a nested deferred layer or tooltip loses its style after traversal.
#[test]
fn deferred_layers_and_tooltips_opened_in_a_scope_draw_under_it() {
    let mut app = TestAppContext::single();
    let seen = Rc::new(Cell::new(0));
    let (_, cx) = app.add_window_view(|_, _| Layers(seen.clone()));
    assert_eq!(seen.get(), 3, "both deferred phases must run before hover");
    cx.simulate_mouse_move(point(px(10.), px(10.)), None, Modifiers::default());
    cx.dispatcher.advance_clock(Duration::from_millis(800));
    cx.run_until_parked();
    cx.update(|window, cx| window.draw(cx).clear());
    assert_eq!(seen.get(), 15, "tooltip and deferred phases must all run");
}

/// A leaf measured after its registration scope has returned.
struct Measured(Rc<Cell<bool>>);

impl Render for Measured {
    /// Force intrinsic measurement by using an unsized child.
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .flex()
            .child(Scoped(Measured(self.0.clone()).into_any_element()))
    }
}

impl IntoElement for Measured {
    type Element = Self;

    /// Pass the custom leaf to the layout engine.
    fn into_element(self) -> Self {
        self
    }
}

impl Element for Measured {
    type RequestLayoutState = ();
    type PrepaintState = ();

    /// The leaf has no keyed state.
    fn id(&self) -> Option<ElementId> {
        None
    }

    /// The leaf has no inspector metadata.
    fn source_location(&self) -> Option<&'static Location<'static>> {
        None
    }

    /// Verify the actual callback rather than just the registration context.
    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        _: &mut App,
    ) -> (LayoutId, ()) {
        let measured = self.0.clone();
        let id = window.request_measured_layout(Style::default(), move |_, _, window, cx| {
            assert_eq!(active(cx), Some(7), "measurement lost registration scope");
            assert_eq!(window.rem_size(), px(23.), "measurement lost rem size");
            measured.set(true);
            size(px(20.), px(20.))
        });
        (id, ())
    }

    /// The leaf needs only intrinsic layout.
    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        _: &mut Window,
        _: &mut App,
    ) {
    }

    /// The leaf has no painted content.
    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        _: &mut (),
        _: &mut Window,
        _: &mut App,
    ) {
    }
}

/// Dropping measurement capture would size a scoped child using the enclosing window's metrics.
#[test]
fn measured_layout_restores_the_registration_value_and_rem() {
    let mut app = TestAppContext::single();
    let measured = Rc::new(Cell::new(false));
    app.add_window(|_, _| Measured(measured.clone()));
    assert!(measured.get(), "layout never measured the leaf");
}

/// Drive an immediate viewport change through a scoped click handler.
struct ZoomClick;

impl Render for ZoomClick {
    /// Bounds delivery must suspend both parts of the caller's scope and then restore them.
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        Scoped(
            div()
                .id("zoom")
                .size(px(44.))
                .on_click(|_, window, cx| {
                    assert_eq!((active(cx), window.rem_size()), (Some(7), px(23.)));
                    window.set_content_zoom(1.5, cx);
                    assert_eq!((active(cx), window.rem_size()), (Some(7), px(23.)));
                })
                .into_any_element(),
        )
    }
}

/// Applying zoom directly inside a click would give bounds observers the subtree's metrics.
#[test]
fn scoped_zoom_click_delivers_bounds_in_the_window_context() {
    let mut app = TestAppContext::single();
    let seen = Rc::new(Cell::new(None));
    let (_, cx) = app.add_window_view(|window, cx| {
        window.set_rem_size(px(14.));
        window.set_ambient(Some(Rc::new(1u32)), cx);
        let seen = seen.clone();
        cx.observe_window_bounds(window, move |_, window, cx| {
            seen.set(Some((active(cx), window.rem_size(), window.content_zoom())));
        })
        .detach();
        ZoomClick
    });
    let at = point(px(10.), px(10.));
    cx.simulate_mouse_move(at, None, Modifiers::default());
    cx.simulate_click(at, Modifiers::default());
    assert_eq!(
        seen.get(),
        Some((Some(1), px(14.), 1.5)),
        "bounds observer inherited click scope"
    );
}

/// Switching context only for subtrees would give zoom observers the inner window's theme.
#[test]
fn zooming_the_outer_window_from_an_inner_update_preserves_both_contexts() {
    let mut app = TestAppContext::single();
    let seen = Rc::new(Cell::new(None));
    let a = app.add_window(|window, cx| {
        window.set_ambient(Some(Rc::new(1u32)), cx);
        let seen = seen.clone();
        cx.observe_window_bounds(window, move |_, window, cx| {
            seen.set(Some((active(cx), window.content_zoom())));
        })
        .detach();
        Empty
    });
    let b = blank(&mut app);
    app.update_window(a.into(), |_, outer, cx| {
        cx.update_window(b, |_, inner, cx| {
            inner.set_ambient(Some(Rc::new(2u32)), cx);
            outer.set_content_zoom(1.5, cx);
            assert_eq!(active(cx), Some(2), "zoom leaked the outer window's theme");
            assert_eq!(seen.get(), Some((Some(1), 1.5)));
        })
        .unwrap();
    })
    .unwrap();
}

/// A focused node with listeners installed inside and outside the same scope.
struct Listeners {
    focus: FocusHandle,
    seen: Rc<RefCell<Vec<(&'static str, Option<u32>)>>>,
}

impl Render for Listeners {
    /// Put all callbacks on one dispatch node so propagation cannot hide a missing listener.
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let focus = self.focus.clone();
        let seen = self.seen.clone();
        canvas(
            move |_, window, cx| window.set_focus_handle(&focus, cx),
            move |_, _, window, cx| {
                window.with_ambient(Rc::new(7u32), cx, |window, _| {
                    let mouse = seen.clone();
                    window.on_mouse_event(move |_: &MouseMoveEvent, phase, _, cx| {
                        if phase.capture() {
                            mouse.borrow_mut().push(("mouse", active(cx)));
                        }
                    });
                    let key = seen.clone();
                    window.on_key_event(move |_: &KeyDownEvent, phase, _, cx| {
                        if phase.capture() {
                            key.borrow_mut().push(("key", active(cx)));
                        }
                    });
                    let modifiers = seen.clone();
                    window.on_modifiers_changed(move |_, _, cx| {
                        modifiers.borrow_mut().push(("modifiers", active(cx)))
                    });
                    let action = seen.clone();
                    window.on_action(TypeId::of::<NoAction>(), move |_, phase, _, cx| {
                        if phase.capture() {
                            action.borrow_mut().push(("action", active(cx)));
                        }
                    });
                    let conditional = seen.clone();
                    let accessibility = seen.clone();
                    window.on_a11y_action(
                        accesskit::NodeId(7),
                        accesskit::Action::Click,
                        move |_, _, cx| {
                            accessibility
                                .borrow_mut()
                                .push(("accessibility", active(cx)));
                        },
                    );
                    window.on_action_when(
                        true,
                        TypeId::of::<NoAction>(),
                        move |_, phase, _, cx| {
                            if phase.capture() {
                                conditional.borrow_mut().push(("conditional", active(cx)));
                            }
                        },
                    );
                });
                window.on_mouse_event(move |_: &MouseMoveEvent, phase, _, cx| {
                    if phase.capture() {
                        seen.borrow_mut().push(("outside", active(cx)));
                    }
                });
            },
        )
        .size_full()
    }
}

/// Directly storing scoped listeners would route input to the window's theme instead.
#[test]
fn scoped_event_listeners_restore_their_value_without_leaking_to_siblings() {
    let mut app = TestAppContext::single();
    let seen = Rc::new(RefCell::new(Vec::new()));
    let (_, cx) = app.add_window_view(|window, cx| {
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        Listeners {
            focus,
            seen: seen.clone(),
        }
    });
    cx.simulate_mouse_move(point(px(10.), px(10.)), None, Modifiers::default());
    cx.simulate_keystrokes("a");
    cx.simulate_modifiers_change(Modifiers {
        shift: true,
        ..Default::default()
    });
    cx.dispatch_action(NoAction);
    #[cfg(not(target_family = "wasm"))]
    cx.update(|window, cx| {
        window.handle_a11y_action(
            accesskit::ActionRequest {
                action: accesskit::Action::Click,
                target_tree: accesskit::TreeId::ROOT,
                target_node: accesskit::NodeId(7),
                data: None,
            },
            cx,
        );
    });
    let events = seen.borrow();
    #[cfg(not(target_family = "wasm"))]
    assert!(
        events.contains(&("accessibility", Some(7))),
        "accessibility action missed scope: {events:?}"
    );
    for kind in ["mouse", "key", "modifiers", "action", "conditional"] {
        assert!(
            events.contains(&(kind, Some(7))),
            "{kind} missed its scope: {events:?}"
        );
    }
    assert!(
        events.contains(&("outside", None)),
        "unscoped listener missed: {events:?}"
    );
}

/// A nested draw must clear its caller's scope mirror before registering unscoped listeners.
#[test]
fn drawing_in_a_scope_registers_siblings_under_the_window() {
    let mut app = TestAppContext::single();
    let seen = Rc::new(RefCell::new(Vec::new()));
    let (_, cx) = app.add_window_view(|_, cx| Listeners {
        focus: cx.focus_handle(),
        seen: seen.clone(),
    });
    cx.update(|window, cx| {
        window.set_ambient(Some(Rc::new(1u32)), cx);
        window.with_ambient(Rc::new(9u32), cx, |window, cx| {
            window.draw(cx).clear();
            assert_eq!(active(cx), Some(9));
        });
    });
    cx.simulate_mouse_move(point(px(10.), px(10.)), None, Modifiers::default());
    assert!(
        seen.borrow().contains(&("outside", Some(1))),
        "nested draw captured caller scope"
    );
}

/// Dispatch during a draw after replacing the window's stored value.
struct DrawAction {
    focus: FocusHandle,
    dispatched: Rc<Cell<Option<u32>>>,
    seen: Rc<RefCell<Vec<Option<u32>>>>,
}

impl Render for DrawAction {
    /// Record the remainder of this draw and the value sampled by the next one.
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let dispatched = self.dispatched.clone();
        if active(cx) == Some(1) {
            assert!(!window.set_ambient(Some(Rc::new(2u32)), cx));
            self.focus.dispatch_action(&NoAction, window, cx);
        }
        self.seen.borrow_mut().push(active(cx));
        div()
            .track_focus(&self.focus)
            .capture_action(move |_: &NoAction, _, cx| dispatched.set(active(cx)))
    }
}

/// Both the nested action and the remainder of the draw must keep the original snapshot.
#[test]
fn synchronous_action_keeps_the_current_draw_snapshot() {
    let mut app = TestAppContext::single();
    let seen = Rc::new(RefCell::new(Vec::new()));
    let dispatched = Rc::new(Cell::new(None));
    let handle = app.add_window(|_, cx| DrawAction {
        focus: cx.focus_handle(),
        dispatched: dispatched.clone(),
        seen: seen.clone(),
    });
    app.update_window(handle.into(), |_, window, cx| {
        seen.borrow_mut().clear();
        window.set_ambient(Some(Rc::new(1u32)), cx);
        window.draw(cx).clear();
        assert_eq!(
            dispatched.get(),
            Some(1),
            "action read the next draw's theme"
        );
        window.draw(cx).clear();
        assert_eq!(
            *seen.borrow(),
            [Some(1), Some(2)],
            "action changed the running draw"
        );
    })
    .unwrap();
}

/// A scoped mouse callback that dispatches directly to a focused child.
struct Dispatch {
    focus: FocusHandle,
    ancestor: Rc<Cell<Option<Option<u32>>>>,
}

impl Render for Dispatch {
    /// Register the ancestor outside the scope and dispatch from inside it.
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let ancestor = self.ancestor.clone();
        let focus = self.focus.clone();
        div()
            .size_full()
            .capture_action(move |_: &NoAction, _, cx| ancestor.set(Some(active(cx))))
            .child(div().track_focus(&self.focus).child(canvas(
                |_, _, _| {},
                move |_, _, window, cx| {
                    window.with_ambient(Rc::new(7u32), cx, |window, _| {
                        window.on_mouse_event(move |_: &MouseMoveEvent, phase, window, cx| {
                            if phase.capture() {
                                focus.dispatch_action(&NoAction, window, cx);
                                assert_eq!(active(cx), Some(7));
                            }
                        });
                    });
                },
            )))
    }
}

/// Dispatching under the mouse callback's scope would give an unscoped ancestor the child's theme.
#[test]
fn synchronous_actions_use_the_ancestor_registration_context() {
    let mut app = TestAppContext::single();
    let ancestor = Rc::new(Cell::new(None));
    let (_, cx) = app.add_window_view(|_, cx| Dispatch {
        focus: cx.focus_handle(),
        ancestor: ancestor.clone(),
    });
    cx.simulate_mouse_move(point(px(10.), px(10.)), None, Modifiers::default());
    assert_eq!(
        ancestor.get(),
        Some(None),
        "ancestor inherited dispatching scope"
    );
}
