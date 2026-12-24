use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::kbd::Kbd;
use gpui_kit::component::{ActiveTheme as _, Sizable as _, h_flex};
use gpui_kit::{App, IntoElement, ParentElement as _, Styled as _, Window};
use launcher::SearchTab;

pub(super) type SelectTabFn = Box<dyn Fn(&SearchTab, &mut Window, &mut App) + 'static>;

/// Renders the horizontal category capsule tab bar (`全部 / 应用 / 文件 / 剪贴板 / 系统`).
pub(super) fn render_tab_bar(
    active_tab: SearchTab,
    on_select: SelectTabFn,
    cx: &App,
) -> impl IntoElement + use<> {
    let cb = std::rc::Rc::new(on_select);
    let mut pills = h_flex().items_center().gap_1();
    for (idx, tab) in SearchTab::ALL.into_iter().enumerate() {
        let selected = tab == active_tab;
        let handler = cb.clone();
        let mut btn = Button::new(("launcher-tab", idx))
            .xsmall()
            .label(tab.label());
        btn = if selected { btn.primary() } else { btn.ghost() };
        pills = pills.child(btn.on_click(move |_, window, cx| handler(&tab, window, cx)));
    }

    h_flex()
        .w_full()
        .flex_shrink_0()
        .justify_between()
        .items_center()
        .px_4()
        .py_2()
        .border_b_1()
        .border_color(cx.theme().border)
        .child(pills)
        .child(
            h_flex()
                .items_center()
                .gap_1()
                .text_xs()
                .text_color(cx.theme().muted_foreground)
                .child(Kbd::label("Alt+←/→"))
                .child("切分类"),
        )
}
