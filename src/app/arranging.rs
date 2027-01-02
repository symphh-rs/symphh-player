//! Home arranged on the page itself: every section is taken by the hand and
//! put elsewhere, shown another way or taken off the page. Nothing on the
//! cards can be clicked meanwhile.

use std::cmp::Ordering as Side_;

use symphh_engine::home::{self, Layout, Section, Shape, shape_of};

use super::home_screen::LAYOUTS;
use super::*;

/// How far the frame of a section is from what is in it.
const FRAME: f32 = 10.;
/// The same above a section, where its bar stands on the frame: clear of the
/// name under it. A tile has room for it on its own edge.
const ABOVE: f32 = 26.;
/// A section narrower than this has no arrows on its bar. It can be dragged.
const NARROW: f32 = 430.;
/// And one narrower than this has no name on it either.
const NAMED: f32 = 340.;

/// A section on its way to another place, as it is under the pointer.
struct DraggedSection(Section);

impl Render for DraggedSection {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = cx.m3();
        h_flex()
            .px_4()
            .h(px(44.))
            .gap_2()
            .items_center()
            .rounded(px(16.))
            .shadow_lg()
            .border_2()
            .border_color(p.primary)
            .bg(p.surface_container_high)
            .text_color(p.on_surface)
            .font_family(DISPLAY_FONT)
            .font_weight(FontWeight::MEDIUM)
            .child(Icon::new(Lucide::GripVertical).small())
            .child(self.0.name())
    }
}

/// The signs of the three ways a section can be shown.
const SHAPES: [(Shape, Lucide, &str); 3] =
    [(Shape::Row, Lucide::GalleryHorizontal, "Row"), (Shape::Grid, Lucide::LayoutGrid, "Grid"), (Shape::List, Lucide::List, "List")];

impl Shell {
    /// Open Home to be arranged.
    pub(super) fn start_arranging(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.go(View::Home, window, cx);
        self.page_scroll.set_offset(point(px(0.), px(0.)));
        self.arranging = true;
        cx.notify();
    }

    /// False when it was not being arranged.
    pub(super) fn stop_arranging(&mut self, cx: &mut Context<Self>) -> bool {
        let was = std::mem::take(&mut self.arranging);
        if was {
            self.page_scroll.set_offset(point(px(0.), px(0.)));
            cx.notify();
        }
        was
    }

    /// Show a section as a row, a grid or a list, and keep it.
    pub(super) fn shape_section(&mut self, section: Section, shape: Shape, cx: &mut Context<Self>) {
        self.settings.home_shapes = home::shaped(&self.settings.home_shapes, section, shape);
        self.save_settings();
        cx.notify();
    }

    /// Row, grid or list, as three signs.
    pub(super) fn shape_buttons(&self, section: Section, usable: bool, p: Palette, cx: &mut Context<Self>) -> Div {
        let now = shape_of(&self.settings.home_shapes, section);
        h_flex().flex_none().gap_0p5().children(SHAPES.iter().enumerate().map(|(n, (shape, icon, name))| {
            let (shape, lit) = (*shape, *shape == now);
            Button::new(("home-shape", section as usize * SHAPES.len() + n))
                .ghost()
                .size(px(32.))
                .rounded(ButtonRounded::Size(px(10.)))
                .when(lit, |button| button.bg(p.secondary_container))
                .icon(Icon::new(*icon).text_color(if lit { p.on_secondary_container } else { p.on_surface_variant }))
                .tooltip(*name)
                .accessibility_label(format!("{}: {name}", section.name()))
                .selected(lit)
                .disabled(!usable)
                .on_click(cx.listener(move |this, _, _, cx| this.shape_section(section, shape, cx)))
        }))
    }

    /// The arrows that move a section up and down. The banner has none.
    pub(super) fn section_arrows(&self, section: Section, cx: &mut Context<Self>) -> Option<Div> {
        let sections = home::arranged(&self.settings.home);
        let arrow = |id: &'static str, icon: IconName, tip: &'static str, up: bool| {
            Button::new((id, section as usize))
                .ghost()
                .size(px(32.))
                .rounded(ButtonRounded::Size(px(16.)))
                .icon(Icon::new(icon))
                .tooltip(tip)
                // At the end there is nowhere to go.
                .disabled(home::moved(&sections, section, up) == sections)
                .on_click(cx.listener(move |this, _, _, cx| this.arrange_home(|sections| home::moved(sections, section, up), cx)))
        };
        section.moves().then(|| {
            h_flex()
                .flex_none()
                .gap_0p5()
                .child(arrow("home-up", IconName::ChevronUp, "Move up", true))
                .child(arrow("home-down", IconName::ChevronDown, "Move down", false))
        })
    }

    /// `drawn`, which is a section of Home, in a frame by which it is dragged
    /// while Home is arranged. Otherwise as it is.
    pub(super) fn to_arrange(&self, drawn: Div, section: Section, wide: f32, tile: bool, p: Palette, cx: &mut Context<Self>) -> Div {
        if !self.arranging {
            return drawn;
        }
        let order: Vec<Section> = home::arranged(&self.settings.home).into_iter().map(|(section, _)| section).collect();
        let tiles = tile && self.settings.home_layout == Layout::Tiles;
        let above = if tile || !section.moves() { FRAME } else { ABOVE };
        let drag = move |_: &DraggedSection, _: Point<Pixels>, _: &mut Window, cx: &mut App| cx.new(|_| DraggedSection(section));
        let frame = div()
            .id(("home-frame", section as usize))
            .absolute()
            .top(px(-above))
            .bottom(px(-FRAME))
            .left(px(-FRAME))
            .right(px(-FRAME))
            .rounded(px(24.))
            .border_1()
            .border_dashed()
            .border_color(p.outline)
            // What is under it cannot be clicked. The wheel still turns the page.
            .block_mouse_except_scroll()
            .when(section.moves(), |frame| {
                frame
                    .cursor_grab()
                    .hover(|s| s.bg(p.on_surface.opacity(0.04)))
                    .on_drag(DraggedSection(section), drag)
                    // A line where it will be. Tiles change places with each
                    // other in all directions, so there it is the whole frame.
                    .drag_over::<DraggedSection>(move |frame, dragged, _, _| {
                        let at = |wanted: Section| order.iter().position(|one| *one == wanted);
                        match at(dragged.0).cmp(&at(section)) {
                            _ if !dragged.0.moves() => frame,
                            Side_::Equal => frame,
                            _ if tiles => frame.border_2().border_color(p.primary).bg(p.primary.opacity(0.10)),
                            Side_::Less => frame.border_color(p.primary).border_b_4(),
                            Side_::Greater => frame.border_color(p.primary).border_t_4(),
                        }
                    })
                    .on_drop(cx.listener(move |this, dragged: &DraggedSection, _, cx| {
                        let dragged = dragged.0;
                        this.arrange_home(|sections| home::dropped(sections, dragged, section), cx)
                    }))
            });
        let grip = if section.moves() { Lucide::GripVertical } else { Lucide::Pin };
        let line = || div().flex_none().w(px(1.)).h(px(18.)).mx_1().bg(p.outline_variant);
        let bar = h_flex()
            .id(("home-bar", section as usize))
            .absolute()
            .top(px(-above - 19.))
            .left(px(8.))
            .max_w(px(wide))
            .h(px(38.))
            .pl_3()
            .pr_1()
            .gap_1()
            .items_center()
            .rounded_full()
            .bg(p.surface_container_high)
            .border_1()
            .border_color(p.outline_variant)
            .shadow_md()
            .block_mouse_except_scroll()
            .when(section.moves(), |bar| bar.cursor_grab().on_drag(DraggedSection(section), drag))
            .child(Icon::new(grip).small().text_color(p.on_surface_variant))
            // Where there is no room for the name it can be read below the bar.
            .when(wide >= NAMED || !section.moves(), |bar| {
                bar.child(div().min_w_0().truncate().px_1().text_sm().font_weight(FontWeight::MEDIUM).child(section.name()))
            })
            .children(self.section_arrows(section, cx).filter(|_| wide >= NARROW))
            .when(section.moves(), |bar| bar.child(line()).child(self.shape_buttons(section, true, p, cx)).child(line()))
            .child(
                Button::new(("home-hide", section as usize))
                    .ghost()
                    .size(px(32.))
                    .rounded(ButtonRounded::Size(px(16.)))
                    .icon(Icon::new(Lucide::EyeOff))
                    .tooltip("Do not show")
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.arrange_home(|sections| home::switched(sections, section, false), cx)
                    })),
            );
        div().relative().child(drawn).child(frame).child(bar)
    }

    /// Home with all its sections to be taken by the hand.
    pub(super) fn arranging_page(&self, p: Palette, cx: &mut Context<Self>) -> AnyElement {
        let detail = match self.settings.home_layout {
            Layout::Columns | Layout::Tiles => "Drag a section to move it. Lists stand at the side. Tabs can be dragged too.",
            _ => "Drag a section to move it. Tabs can be dragged too.",
        };
        let round = |id: &'static str, label: &'static str| Button::new(id).rounded(ButtonRounded::Size(px(20.))).label(label);
        let layout = choices(
            "arranging-layout",
            &LAYOUTS,
            self.settings.home_layout,
            true,
            cx.listener(|this, layout: &Layout, _, cx| {
                this.settings.home_layout = *layout;
                this.save_settings();
                cx.notify();
            }),
        );
        let head = v_flex()
            .flex_none()
            .w_full()
            .px_8()
            .pt_5()
            .pb_3()
            .gap_3()
            .border_b_1()
            .border_color(p.outline_variant)
            .child(
                h_flex()
                    .w_full()
                    .gap_4()
                    .justify_between()
                    .items_center()
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .child(headline("Arranging Home"))
                            .child(div().text_sm().text_color(p.on_surface_variant).child(detail)),
                    )
                    .child(
                        h_flex()
                            .flex_none()
                            .gap_2()
                            .child(round("arranging-reset", "Reset").outline().on_click(cx.listener(|this, _, window, cx| this.reset_home_screen(window, cx))))
                            .child(round("arranging-done", "Done").primary().on_click(cx.listener(|this, _, _, cx| {
                                this.stop_arranging(cx);
                            }))),
                    ),
            )
            .child(h_flex().w_full().flex_wrap().gap_x_6().gap_y_3().items_center().child(layout).child(self.home_width_control(p)));
        let hidden: Vec<Section> =
            home::arranged(&self.settings.home).into_iter().filter(|(_, on)| !on).map(|(section, _)| section).collect();
        let none = hidden.is_empty();
        let chips: Vec<_> = hidden
            .into_iter()
            .map(|section| {
                Button::new(("home-show", section as usize))
                    .outline()
                    .rounded(ButtonRounded::Size(px(18.)))
                    .h(px(36.))
                    .icon(Icon::new(IconName::Plus))
                    .label(section.name())
                    .tooltip("Show on Home")
                    .on_click(cx.listener(move |this, _, _, cx| this.arrange_home(|sections| home::switched(sections, section, true), cx)))
            })
            .collect();
        let foot = h_flex()
            .id("home-not-shown")
            .flex_none()
            .w_full()
            .min_h(px(56.))
            .px_8()
            .py_2()
            .mb(self.foot())
            .gap_2()
            .flex_wrap()
            .items_center()
            .border_t_1()
            .border_color(p.outline_variant)
            .bg(p.surface_container_low)
            .drag_over::<DraggedSection>(move |foot, _, _, _| foot.bg(p.secondary_container))
            .on_drop(cx.listener(|this, dragged: &DraggedSection, _, cx| {
                let dragged = dragged.0;
                this.arrange_home(|sections| home::switched(sections, dragged, false), cx)
            }))
            .child(div().pr_2().text_sm().text_color(p.on_surface_variant).child(if none {
                "Everything is shown. Drop a section here to take it off Home."
            } else {
                "Not shown"
            }))
            .children(chips);
        v_flex()
            .size_full()
            .min_h_0()
            .child(head)
            .child(
                scroll_page("home", &self.page_scroll)
                    .child(self.home_column().pt(px(32.)).pb_4().child(self.home_laid_out(p, cx))),
            )
            .child(foot)
            .on_drag_move(cx.listener(|this, _: &DragMoveEvent<DraggedSection>, window, cx| {
                if this.home_drag_speed(window) != 0. {
                    cx.notify();
                }
            }))
            .into_any_element()
    }

    fn home_drag_speed(&self, window: &Window) -> f32 {
        let page = self.page_scroll.bounds();
        let at = window.mouse_position();
        // Beside the page tabs are dragged, and over its foot it is hidden.
        let over = at.x >= page.left() && at.x <= page.right() && at.y >= page.top() - px(40.) && at.y <= page.bottom();
        if over { arrange::edge_speed(f32::from(at.y), f32::from(page.top()), f32::from(page.bottom())) } else { 0. }
    }

    /// A section held at the top or the foot of the page moves the page on,
    /// for as long as it is held there.
    pub(super) fn scroll_home_to_drag(&self, window: &mut Window, cx: &App) {
        if !self.arranging || !cx.has_active_drag() {
            return;
        }
        let speed = self.home_drag_speed(window);
        if speed != 0. {
            let (now, far) = (self.page_scroll.offset(), self.page_scroll.max_offset().y);
            self.page_scroll.set_offset(point(now.x, (now.y - px(speed)).clamp(-far, px(0.))));
            window.request_animation_frame();
        }
    }
}
