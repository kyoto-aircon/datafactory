//! Actions, menus, and the keymap. One action = one command, reachable from the
//! menu bar, the keymap, and (where frequent) the top-bar chip.
//!
//! Two menu front-ends share one spec (`menu_specs`):
//! - macOS: `cx.set_menus(app_menus())` renders a real native menu bar (gpui 0.2.2
//!   only builds one there); menu items show their bound keystroke automatically.
//! - Windows/Linux: gpui 0.2.2 does not create a native menu bar there, so
//!   `ui.rs` draws an in-app menu bar from the same spec and dispatches the same
//!   actions via `window.dispatch_action`.
//!
//! UX basis (see docs/UI.md "Menus & settings"): the menu bar is the primary
//! discovery surface of a desktop app (Apple HIG: File/Edit/View/Window/Help,
//! max ~10 top-level menus); "…" marks commands that open a dialog (Open…,
//! Settings…); standard shortcut assignments; "secondary" = Cmd on macOS, Ctrl
//! elsewhere; no plain-letter bindings — those keys type into the selected
//! node's word.

// NB: no `use gpui::*` here — it would shadow the built-in #[test] with gpui's
// own test attribute macro and the test build recurses.
use gpui::{Action, KeyBinding, Menu, MenuItem, actions};

actions!(
    factory,
    [
        // File
        New,
        Open,
        OpenFolder,
        Save,
        SaveAs,
        // Edit
        DeleteSelected,
        Cancel,
        Backspace,
        Settings,
        // View
        UiZoomIn,
        UiZoomOut,
        UiZoomReset,
        ToggleOutput,
        ToggleInspector,
        ToggleTree,
        ToggleTabs,
        ResetStageView,
        SetThemeBase,
        SetThemePixel,
        SetThemeBlueprint,
        SnapToGridOn,
        SnapToGridOff,
        // Factory
        ConvertToFactory,
        Gate,
        Validate,
        Compile,
        Run,
        TargetJavaScript,
        TargetPython,
        TargetRust,
        ToolSelect,
        ToolSource,
        ToolFilter,
        ToolTransform,
        ToolAi,
        ToolSink,
        ToolConnect,
        ToolDelete,
        // Help
        GettingStarted,
        About,
        Feedback,
        // chip-only (Settings panel / titlebar), no menu entry, no keybind
        Update,
    ]
);

/// One entry in a menu. `key` is the keymap string (label rendered per-OS);
/// `make` builds the action so both menu front-ends dispatch the same thing.
pub enum SpecItem {
    Item {
        label: &'static str,
        key: Option<&'static str>,
        make: fn() -> Box<dyn Action>,
    },
    Sep,
    Sub {
        label: &'static str,
        items: Vec<SpecItem>,
    },
}

pub struct MenuSpec {
    pub name: &'static str,
    pub items: Vec<SpecItem>,
}

macro_rules! item {
    ($label:literal, $key:expr, $action:ident) => {
        SpecItem::Item {
            label: $label,
            key: $key,
            make: || Box::new($action),
        }
    };
}

pub fn menu_specs() -> Vec<MenuSpec> {
    vec![
        MenuSpec {
            name: "File",
            items: vec![
                item!("New", Some("secondary-n"), New),
                item!("Open…", Some("secondary-o"), Open),
                item!("Open Folder…", None, OpenFolder),
                item!("Save", Some("secondary-s"), Save),
                item!("Save As…", Some("secondary-shift-s"), SaveAs),
            ],
        },
        MenuSpec {
            name: "Edit",
            items: vec![
                item!("Delete Selected Node", Some("delete"), DeleteSelected),
                item!("Cancel", Some("escape"), Cancel),
                SpecItem::Sep,
                item!("Settings…", Some("secondary-,"), Settings),
            ],
        },
        MenuSpec {
            name: "View",
            items: vec![
                item!("UI Zoom In", Some("secondary-="), UiZoomIn),
                item!("UI Zoom Out", Some("secondary--"), UiZoomOut),
                item!("UI Zoom Reset", Some("secondary-0"), UiZoomReset),
                SpecItem::Sep,
                item!("Toggle Output Panel", None, ToggleOutput),
                item!("Toggle Inspector", None, ToggleInspector),
                item!("Project Tree", None, ToggleTree),
                item!("Tab Bar", None, ToggleTabs),
                item!("Reset Stage View", None, ResetStageView),
                SpecItem::Sep,
                SpecItem::Sub {
                    label: "Theme",
                    items: vec![
                        item!("Pixel (default)", None, SetThemePixel),
                        item!("Base", None, SetThemeBase),
                        item!("Blueprint", None, SetThemeBlueprint),
                    ],
                },
                SpecItem::Sub {
                    label: "Snap to Grid",
                    items: vec![
                        item!("Off (default)", None, SnapToGridOff),
                        item!("On", None, SnapToGridOn),
                    ],
                },
            ],
        },
        MenuSpec {
            name: "Factory",
            items: vec![
                item!("Convert to Factory", None, ConvertToFactory),
                item!("Gate Selected Machine", None, Gate),
                SpecItem::Sep,
                item!("Validate", None, Validate),
                item!("Compile", None, Compile),
                item!("Run", Some("secondary-r"), Run),
                SpecItem::Sep,
                SpecItem::Sub {
                    label: "Compile Target",
                    items: vec![
                        item!("JavaScript", Some("secondary-1"), TargetJavaScript),
                        item!("Python", Some("secondary-2"), TargetPython),
                        item!("Rust", Some("secondary-3"), TargetRust),
                    ],
                },
                SpecItem::Sub {
                    label: "Tool",
                    items: vec![
                        item!("Select", None, ToolSelect),
                        item!("Source", None, ToolSource),
                        item!("Filter", None, ToolFilter),
                        item!("Transform", None, ToolTransform),
                        item!("AI Node", None, ToolAi),
                        item!("Sink", None, ToolSink),
                        item!("Connect", None, ToolConnect),
                        item!("Delete", None, ToolDelete),
                    ],
                },
            ],
        },
        MenuSpec {
            name: "Help",
            items: vec![
                // first-run guidance inside the app (issue #37); F1 anywhere
                item!("Getting Started", Some("f1"), GettingStarted),
                SpecItem::Sep,
                item!("Send Feedback", None, Feedback),
                item!("About DataFactory", None, About),
            ],
        },
    ]
}

fn to_native(item: SpecItem) -> MenuItem {
    match item {
        SpecItem::Item { label, make, .. } => MenuItem::Action {
            name: label.into(),
            action: make(),
            os_action: None,
        },
        SpecItem::Sep => MenuItem::separator(),
        SpecItem::Sub { label, items } => MenuItem::submenu(Menu {
            name: label.into(),
            items: items.into_iter().map(to_native).collect(),
        }),
    }
}

/// Native menu bar — rendered by gpui only on macOS; stored (unused) elsewhere.
pub fn app_menus() -> Vec<Menu> {
    menu_specs()
        .into_iter()
        .map(|m| Menu {
            name: m.name.into(),
            items: m.items.into_iter().map(to_native).collect(),
        })
        .collect()
}

pub fn key_bindings() -> Vec<KeyBinding> {
    vec![
        KeyBinding::new("secondary-n", New, None),
        KeyBinding::new("secondary-o", Open, None),
        KeyBinding::new("secondary-s", Save, None),
        KeyBinding::new("secondary-shift-s", SaveAs, None),
        KeyBinding::new("secondary-,", Settings, None),
        KeyBinding::new("delete", DeleteSelected, None),
        KeyBinding::new("escape", Cancel, None),
        KeyBinding::new("backspace", Backspace, None),
        KeyBinding::new("secondary-=", UiZoomIn, None),
        KeyBinding::new("secondary--", UiZoomOut, None),
        KeyBinding::new("secondary-0", UiZoomReset, None),
        KeyBinding::new("secondary-r", Run, None),
        KeyBinding::new("secondary-1", TargetJavaScript, None),
        KeyBinding::new("secondary-2", TargetPython, None),
        KeyBinding::new("secondary-3", TargetRust, None),
        KeyBinding::new("f1", GettingStarted, None),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::any::TypeId;
    use std::collections::HashSet;

    fn flatten<'a>(items: &'a [SpecItem], out: &mut Vec<&'a SpecItem>) {
        for i in items {
            match i {
                SpecItem::Sub { items, .. } => flatten(items, out),
                other => out.push(other),
            }
        }
    }

    #[test]
    fn menu_bar_has_conventional_top_level_menus() {
        let names: Vec<&str> = menu_specs().iter().map(|m| m.name).collect();
        assert_eq!(names, ["File", "Edit", "View", "Factory", "Help"]);
        assert!(names.len() <= 10, "keep the menu bar small (HIG)");
    }

    #[test]
    fn menus_reference_real_unique_actions_and_dialogs_have_ellipsis() {
        let specs = menu_specs();
        let mut leaves = Vec::new();
        for m in &specs {
            flatten(&m.items, &mut leaves);
        }
        let mut seen = HashSet::new();
        for leaf in &leaves {
            if let SpecItem::Item { label, make, .. } = leaf {
                assert!(seen.insert(make().as_any().type_id()), "duplicate action: {label}");
                if label.ends_with('…') {
                    assert!(
                        matches!(
                            leaf,
                            SpecItem::Item { label: "Open…" | "Open Folder…" | "Save As…" | "Settings…", .. }
                        ),
                        "only dialog-opening items take an ellipsis: {label}"
                    );
                }
            }
        }
        let find = |menu: &str, label: &str| {
            let specs = menu_specs();
            specs
                .iter()
                .find(|m| m.name == menu)
                .map(|m| {
                    let mut leaves = Vec::new();
                    flatten(&m.items, &mut leaves);
                    leaves.iter().any(|i| matches!(i, SpecItem::Item { label: l, .. } if *l == label))
                })
                .unwrap_or(false)
        };
        assert!(find("File", "New") && find("File", "Save") && find("File", "Save As…") && find("File", "Open…") && find("File", "Open Folder…"));
        assert!(find("Edit", "Settings…"));
        assert!(find("View", "UI Zoom In"));
        assert!(find("View", "Project Tree") && find("View", "Tab Bar"));
        assert!(find("Factory", "Run") && find("Factory", "Convert to Factory"));
        assert!(find("Help", "About DataFactory"));
        // issue #37: the in-app guide is reachable from Help and from F1
        assert!(find("Help", "Getting Started"));
        // feedback opens the browser on GitHub's own form: no in-app dialog, so
        // no ellipsis (and no keybind — it is a menu command, not a frequent one)
        assert!(find("Help", "Send Feedback"));
        // submenus exist
        let factory = specs.iter().find(|m| m.name == "Factory").unwrap();
        let subs: Vec<&str> = factory
            .items
            .iter()
            .filter_map(|i| match i {
                SpecItem::Sub { label, .. } => Some(*label),
                _ => None,
            })
            .collect();
        assert_eq!(subs, ["Compile Target", "Tool"]);
    }

    #[test]
    fn view_menu_has_theme_submenu_with_both_themes() {
        let specs = menu_specs();
        let view = specs.iter().find(|m| m.name == "View").unwrap();
        let subs: Vec<(&str, Vec<&str>)> = view
            .items
            .iter()
            .filter_map(|i| match i {
                SpecItem::Sub { label, items } => Some((
                    *label,
                    items
                        .iter()
                        .filter_map(|it| match it {
                            SpecItem::Item { label, .. } => Some(*label),
                            _ => None,
                        })
                        .collect(),
                )),
                _ => None,
            })
            .collect();
        assert_eq!(subs.len(), 2);
        assert_eq!(subs[0], ("Theme", vec!["Pixel (default)", "Base", "Blueprint"]));
        assert_eq!(subs[1], ("Snap to Grid", vec!["Off (default)", "On"]));
        // theme + snap switching are menu-only: no keybinds (plain keys type into words)
        for m in &specs {
            let mut leaves = Vec::new();
            flatten(&m.items, &mut leaves);
            for leaf in leaves {
                if let SpecItem::Item { label, key, .. } = leaf {
                    if label.contains("Pixel")
                        || *label == "Base"
                        || *label == "Blueprint"
                        || label.contains("default")
                        || *label == "On"
                    {
                        assert!(key.is_none(), "view item {label} must not be key-bound");
                    }
                }
            }
        }
    }

    #[test]
    fn native_menus_mirror_the_spec() {
        let menus = app_menus();
        let names: Vec<&str> = menus.iter().map(|m| m.name.as_ref()).collect();
        assert_eq!(names, ["File", "Edit", "View", "Factory", "Help"]);
        let file = &menus[0];
        assert!(matches!(&file.items[3], MenuItem::Action { name, .. } if name.as_ref() == "Save"));
        assert!(matches!(&file.items[2], MenuItem::Action { name, .. } if name.as_ref() == "Open Folder…"));
    }

    #[test]
    fn all_keystroke_strings_parse_and_no_plain_letters() {
        // KeyBinding::new panics on a parse error, so building the vec is the test.
        let bindings = key_bindings();
        assert!(bindings.len() >= 10);
        // no plain-letter bindings — those keys type into the selected word
        for b in &bindings {
            for ks in b.keystrokes() {
                let dbg = format!("{:?}", ks);
                let key = dbg
                    .split("key: \"")
                    .nth(1)
                    .and_then(|r| r.split('"').next())
                    .unwrap_or("");
                let has_mod = dbg.contains("control: true") || dbg.contains("platform: true");
                assert!(
                    has_mod || !(key.len() == 1 && key.chars().next().unwrap().is_ascii_alphabetic()),
                    "plain-letter binding {key:?} would break word typing: {dbg}"
                );
            }
        }
    }

    #[test]
    fn every_keyed_menu_item_has_a_matching_binding() {
        let bound: HashSet<TypeId> = key_bindings()
            .iter()
            .map(|b| b.action().as_any().type_id())
            .collect();
        let specs = menu_specs();
        let mut leaves = Vec::new();
        for m in &specs {
            flatten(&m.items, &mut leaves);
        }
        for leaf in leaves {
            if let SpecItem::Item { label, key: Some(_), make } = leaf {
                assert!(
                    bound.contains(&make().as_any().type_id()),
                    "menu item {label} has a key label but no keymap binding"
                );
            }
        }
    }
}
