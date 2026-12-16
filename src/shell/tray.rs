use super::*;
use zbus::zvariant::{ObjectPath, OwnedValue};
const ITEM: &str = "/StatusNotifierItem";
const MENU: &str = "/Menu";
struct Tray(Actions);
#[interface(name = "org.kde.StatusNotifierItem")]
impl Tray {
    #[zbus(property)]
    fn category(&self) -> &str {
        "ApplicationStatus"
    }
    #[zbus(property)]
    fn id(&self) -> &str {
        "spotify-gpui"
    }
    #[zbus(property)]
    fn title(&self) -> &str {
        "spotify-gpui"
    }
    #[zbus(property)]
    fn status(&self) -> &str {
        "Active"
    }
    #[zbus(property)]
    fn icon_name(&self) -> &str {
        "spotify-gpui"
    }
    #[zbus(property)]
    fn item_is_menu(&self) -> bool {
        false
    }
    #[zbus(property)]
    fn menu(&self) -> ObjectPath<'static> {
        ObjectPath::from_static_str_unchecked(MENU)
    }
    fn activate(&self, _x: i32, _y: i32) {
        self.0.emit(Action::Raise)
    }
    fn secondary_activate(&self, _x: i32, _y: i32) {
        self.0.emit(Action::Toggle)
    }
    fn context_menu(&self, _x: i32, _y: i32) {
        self.0.emit(Action::Raise)
    }
}
struct Menu(Actions);
type Properties = HashMap<&'static str, Value<'static>>;
type Layout = (i32, Properties, Vec<Value<'static>>);
const ENTRIES: &[(&str, Action)] = &[
    ("Show window", Action::Raise),
    ("Previous", Action::Previous),
    ("Play / pause", Action::Toggle),
    ("Next", Action::Next),
    ("Toggle mini player", Action::Mini),
    ("Quit controller", Action::Quit),
];
fn entry(id: i32) -> Option<(&'static str, Action)> {
    ENTRIES
        .get(usize::try_from(id).ok()?.checked_sub(1)?)
        .copied()
}
fn properties(id: i32) -> Properties {
    if id == 0 {
        return HashMap::from([("children-display", Value::from("submenu"))]);
    }
    entry(id).map_or_else(HashMap::new, |(title, _)| {
        HashMap::from([
            ("label", Value::from(title)),
            ("enabled", Value::from(true)),
            ("visible", Value::from(true)),
        ])
    })
}
#[interface(name = "com.canonical.dbusmenu")]
impl Menu {
    #[zbus(property)]
    fn version(&self) -> u32 {
        3
    }
    #[zbus(property)]
    fn text_direction(&self) -> &str {
        "ltr"
    }
    #[zbus(property)]
    fn status(&self) -> &str {
        "normal"
    }
    #[zbus(property)]
    fn icon_theme_path(&self) -> Vec<String> {
        vec![]
    }
    #[zbus(out_args("revision", "layout"))]
    fn get_layout(
        &self,
        parent_id: i32,
        recursion_depth: i32,
        _names: Vec<String>,
    ) -> (u32, Layout) {
        let mut children = vec![];
        if parent_id == 0 && recursion_depth != 0 {
            for id in 1..=ENTRIES.len() as i32 {
                children.push(Value::new((id, properties(id), Vec::<Value>::new())));
            }
        }
        (1, (parent_id, properties(parent_id), children))
    }
    fn get_group_properties(&self, ids: Vec<i32>, _names: Vec<String>) -> Vec<(i32, Properties)> {
        ids.into_iter().map(|id| (id, properties(id))).collect()
    }
    fn about_to_show(&self, _id: i32) -> bool {
        false
    }
    fn event(&self, id: i32, event_id: &str, _data: OwnedValue, _time: u32) {
        if event_id == "clicked"
            && let Some((_, action)) = entry(id)
        {
            self.0.emit(action)
        }
    }
}
pub(super) fn serve(bus: &Connection, actions: Actions) -> zbus::Result<()> {
    bus.object_server().at(ITEM, Tray(actions.clone()))?;
    bus.object_server().at(MENU, Menu(actions))?;
    bus.call_method(
        Some("org.kde.StatusNotifierWatcher"),
        "/StatusNotifierWatcher",
        Some("org.kde.StatusNotifierWatcher"),
        "RegisterStatusNotifierItem",
        &(ITEM,),
    )?;
    Ok(())
}
