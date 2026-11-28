//! The right-hand side of the editor: Board, Activity and Wishlist tabs, and the widgets you can
//! put on your profile.

use std::sync::Arc;

use egui::{Align2, Color32, CornerRadius, Frame, Rect, Sense, Stroke, Ui, UiBuilder, pos2, vec2};
use serde_json::Value;

use super::draft::{Game, Slot, Widget};
use super::{Dlg, Editor, Tab, faint, round_icon};
use crate::state::{Id, Map, sid};
use crate::theme::*;
use crate::ui::icons::{self, Icon};
use crate::ui::settings::{mark, remote};
use crate::ui::{App, motion, text};

pub struct Edit {
    pub slot: Slot,
    pub games: Vec<Game>,
    pub q: String,
}

pub const CELL_MIN: f32 = 150.0;
const SUGGESTED: &str = "/users/@me/widgets/suggested-games";
const SEARCH_LIMIT: usize = 40;

#[derive(Clone, Debug, PartialEq, Eq)]
struct GameChoice {
    id: String,
    name: String,
    icon: Option<String>,
}

fn applications(v: &Value) -> &[Value] {
    v["applications"].as_array().map(Vec::as_slice).unwrap_or_default()
}

/// `GET /users/@me/widgets/suggested-games`: two lists of game ids, played and wishlisted.
fn suggested_ids(v: &Value) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for k in ["suggested_games", "suggested_wishlist_games"] {
        for id in v[k].as_array().into_iter().flatten() {
            if let Some(id) = id.as_str().map(str::to_string).or_else(|| id.as_u64().map(|n| n.to_string()))
                && !out.contains(&id)
            {
                out.push(id);
            }
        }
    }
    out
}

fn featured_tiles(apps: &[Value]) -> [Option<&Value>; 2] {
    ["1346069614634864772", "1323482066758930452"].map(|id| apps.iter().find(|a| a["id"].as_str() == Some(id)))
}

#[derive(Clone)]
pub struct Info {
    pub name: String,
    pub cover: Option<String>,
}

/// What `GET /games?game_ids=` says about each game: its name and where its cover is.
pub fn parse_games(v: &Value) -> Vec<(String, Info)> {
    v.as_array()
        .into_iter()
        .flatten()
        .filter_map(|g| {
            let id = g["id"].as_str()?.to_string();
            let cover = match (g["media"]["cover"]["type"].as_str(), g["media"]["cover"]["value"].as_str()) {
                (Some("hash"), Some(h)) => Some(format!("{}/app-icons/{id}/{h}.png?size=256", crate::api::cdn())),
                (Some("url"), Some(u)) => Some(u.to_string()),
                _ => None,
            };
            Some((id, Info { name: g["name"].as_str().unwrap_or("").to_string(), cover }))
        })
        .collect()
}

pub fn want_games(app: &mut App, ids: &[String]) {
    let mut want: Vec<String> = ids.iter().filter(|i| !i.is_empty() && !app.game_info.contains_key(*i)).cloned().collect();
    want.sort_unstable();
    want.dedup();
    for chunk in want.chunks(20) {
        for g in chunk {
            app.game_info.insert(g.clone(), None);
        }
        let q: Vec<String> = chunk.iter().map(|g| format!("game_ids={g}")).collect();
        app.rest("GET", format!("/games?{}", q.join("&")), None, crate::net::Tag::Games(chunk.to_vec()));
    }
}

pub fn game_name<'a>(games: &'a Map<String, Option<Info>>, g: &'a Game) -> &'a str {
    match games.get(&g.id) {
        Some(Some(i)) if g.name.is_empty() => &i.name,
        _ => &g.name,
    }
}

pub fn cover_url(games: &Map<String, Option<Info>>, icons: &Map<Id, Option<String>>, id: &str, size: u32) -> Option<String> {
    if let Some(Some(Info { cover: Some(c), .. })) = games.get(id) {
        return Some(c.clone());
    }
    let a = id.parse::<u64>().ok()?;
    let hash = icons.get(&a)?.as_ref()?;
    Some(format!("{}/app-icons/{a}/{hash}.png?size={size}", crate::api::cdn()))
}

fn game_art(app: &App, id: &str, fallback_icon: Option<&str>) -> Option<String> {
    if let Some(Some(Info { cover: Some(c), .. })) = app.game_info.get(id) {
        return Some(c.clone());
    }
    let a = id.parse::<u64>().ok()?;
    let hash = app
        .app_covers
        .get(&a)
        .and_then(Option::as_ref)
        .or_else(|| app.store.app_icons.get(&a)?.as_ref())
        .map(String::as_str)
        .or(fallback_icon)?;
    Some(format!("{}/app-icons/{a}/{hash}.png?size=256", crate::api::cdn()))
}

fn paint_cover(ui: &Ui, url: &str, r: Rect, radius: CornerRadius) {
    let src = crate::gif::uri(ui.ctx(), url, ui.clip_rect().intersects(r));
    let Ok(egui::load::TexturePoll::Ready { texture }) = egui::Image::new(src.clone()).load_for_size(ui.ctx(), r.size()) else { return };
    let uv = text::cover_uv(texture.size, r.size());
    egui::Image::new(src).uv(uv).corner_radius(radius).show_loading_spinner(false).paint_at(ui, r);
}

fn scrim_alpha(left_alpha: u8, right_alpha: u8, t: f32, vertex_alpha: u8) -> u8 {
    let base = left_alpha as f32 + (right_alpha as f32 - left_alpha as f32) * t.clamp(0.0, 1.0);
    (base * (vertex_alpha as f32 / 255.0)).round() as u8
}

fn paint_scrim(ui: &Ui, r: Rect, radius: CornerRadius, left_alpha: u8, right_alpha: u8) {
    let mut mesh = egui::Mesh::default();
    let size = ui.ctx().fonts(|f| f.font_image_size());
    let mut tess = egui::epaint::Tessellator::new(ui.ctx().pixels_per_point(), Default::default(), size, Vec::new());
    tess.tessellate_rect(&egui::epaint::RectShape::filled(r, radius, Color32::WHITE), &mut mesh);
    for v in &mut mesh.vertices {
        let t = ((v.pos.x - r.left()) / r.width().max(1.0)).clamp(0.0, 1.0);
        v.color = Color32::from_black_alpha(scrim_alpha(left_alpha, right_alpha, t, v.color.a()));
    }
    ui.painter().add(mesh);
}

fn slot_strip_layout(cell: Rect, n: usize) -> (f32, f32, f32, f32, f32) {
    let pad = 12.0f32;
    let (max_w, max_h, max_gap) = (56.0f32, 75.0f32, 8.0f32);
    if n <= 1 {
        let cwid = max_w.min((cell.width() - 2.0 * pad).max(16.0));
        let chgt = (cwid * max_h / max_w).min(cell.height() - 2.0 * pad).max(16.0);
        return (cell.left() + pad, cell.top() + pad, cwid, chgt, max_gap);
    }
    let full = n as f32 * max_w + (n as f32 - 1.0) * max_gap;
    let (cwid, gap) = if full + 2.0 * pad <= cell.width() {
        (max_w, max_gap)
    } else {
        let side = (cell.width() * 0.045).clamp(8.0, pad);
        let gap = ((cell.width() - 2.0 * side) * 0.03).clamp(4.0, max_gap);
        let avail = (cell.width() - 2.0 * side - (n as f32 - 1.0) * gap).max(n as f32 * 16.0);
        ((avail / n as f32).min(max_w), gap)
    };
    let chgt = (cwid * max_h / max_w).min(max_h).min(cell.height() - 2.0 * pad).max(16.0);
    let total = n as f32 * cwid + (n as f32 - 1.0) * gap;
    let left = cell.center().x - total / 2.0;
    let top = cell.top() + ((cell.height() - 16.0 - chgt) * 0.5).clamp(8.0, pad);
    (left, top, cwid, chgt, gap)
}

fn featured_art_rect(cell: Rect) -> Rect {
    let w = cell.height().min(cell.width() * 0.48).max(0.0);
    Rect::from_min_max(pos2(cell.right() - w, cell.top()), cell.right_bottom())
}

fn preview_games(slot: Slot) -> &'static [&'static str] {
    match slot {
        Slot::Favorite => &["1402418696126992445"],
        Slot::Current => &["700136079562375258"],
        Slot::Played => &["1384276457596911676", "1402692356343599254", "1344368447928401961", "1137125502985961543"],
        Slot::Want => &["1314395942253756416", "356875762940379136", "1402418594532298837", "1413176957381771337"],
    }
}

fn cover(ui: &Ui, app: &App, r: Rect, id: Option<&str>, fallback_icon: Option<&str>) {
    let fill = faint(21);
    ui.painter().rect_filled(r, CornerRadius::same(8), fill);
    if let Some(u) = id.and_then(|i| game_art(app, i, fallback_icon)) {
        paint_cover(ui, &u, r, CornerRadius::same(8));
    }
    ui.painter().rect_stroke(r, CornerRadius::same(8), Stroke::new(1.0, faint(31)), egui::StrokeKind::Inside);
}

fn want_icons(app: &mut App, ids: &[String]) {
    let mut want: Vec<u64> = ids.iter().filter_map(|i| i.parse().ok()).filter(|a| !app.app_covers.contains_key(a)).collect();
    want.sort_unstable();
    want.dedup();
    for chunk in want.chunks(20) {
        for a in chunk {
            app.store.app_icons_mut().entry(*a).or_insert(None);
            app.app_covers.insert(*a, None);
        }
        let q: Vec<String> = chunk.iter().map(|a| format!("application_ids={a}")).collect();
        app.rest("GET", format!("/applications/public?{}", q.join("&")), None, crate::net::Tag::AppIcons(chunk.to_vec()));
    }
}

fn region_ink(ed: &Editor) -> Color32 {
    match super::theme_pair(&ed.draft) {
        Some(t) if t.light => Color32::from_rgb(0x1a, 0x1a, 0x1e),
        Some(_) => Color32::WHITE,
        None => pal().header_primary,
    }
}

pub fn tabs(ui: &mut Ui, ed: &mut Editor, x: f32, y: f32, w: f32) {
    let base = region_ink(ed);
    let mut tx = x;
    for (t, label) in [(Tab::Board, "Board"), (Tab::Activity, "Activity"), (Tab::Wishlist, "Wishlist")] {
        let on = ed.tab == t;
        let g = ui.painter().layout_no_wrap(label.into(), medium(14.0), if on { pal().header_primary } else { pal().header_secondary });
        let r = Rect::from_min_size(pos2(tx, y), vec2(g.size().x, 32.0));
        let resp = ui.interact(r, ui.id().with(("profed_tab", label)), Sense::click());
        let ink = if on || resp.hovered() { base } else { base.gamma_multiply(0.76) };
        ui.painter().text(pos2(tx, y + 14.0), Align2::LEFT_CENTER, label, medium(14.0), ink);
        if on {
            ui.painter().rect_filled(Rect::from_min_size(pos2(tx, y + 30.0), vec2(r.width(), 2.0)), 1, base);
        }
        mark(ui, &format!("profed_tab:{label}"), r);
        if resp.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        if resp.clicked() {
            ed.tab = t;
        }
        tx += r.width() + 24.0;
    }
    ui.painter().hline(x..=x + w, y + 31.5, Stroke::new(1.0, pal().border_subtle));
}

/// Draws the right-hand column in `rect` from its top; hands back how tall it came out.
pub fn show(app: &mut App, ed: &mut Editor, ui: &mut Ui, rect: Rect) -> f32 {
    let ink = region_ink(ed);
    tabs(ui, ed, rect.left(), rect.top(), rect.width());
    let body = Rect::from_min_max(pos2(rect.left(), rect.top() + 48.0), rect.right_bottom());
    mark(ui, "profed_board_body", body);
    match ed.tab {
        Tab::Board => board(app, ed, ui, body, ink) + 48.0,
        Tab::Activity => activity(app, ui, body, ink) + 48.0,
        Tab::Wishlist => {
            super::suggest::settle(app);
            let w = wish(app, app.store.me);
            let (h, go) = paint_wishlist(ui, body, &w, ink);
            ed.to_shop |= go;
            let wished = w.skus.clone();
            let more = super::suggest::show(app, ui, body, body.top() + h + 24.0, &wished, ink);
            h + 48.0 + if more > 0.0 { more + 24.0 } else { 0.0 }
        }
    }
}

fn activity(app: &mut App, ui: &mut Ui, r: Rect, ink: Color32) -> f32 {
    let me = app.store.me;
    let live: Vec<crate::state::Activity> = app.store.activities.get(&me).map(|l| crate::ui::presence::shown(l).cloned().collect()).unwrap_or_default();
    let mut y = r.top();
    ui.painter().text(pos2(r.left(), y + 8.0), Align2::LEFT_CENTER, "Current activity", medium(12.0), ink.gamma_multiply(0.88));
    y += 24.0;
    if live.is_empty() {
        ui.painter().text(pos2(r.left(), y + 10.0), Align2::LEFT_CENTER, "Nothing to show right now.", reg(14.0), ink.gamma_multiply(0.76));
        y += 24.0;
    }
    let mut c = ui.new_child(UiBuilder::new().max_rect(Rect::from_min_size(pos2(r.left(), y), vec2(r.width(), 400.0))));
    for a in &live {
        crate::ui::presence::card(&mut c, a, r.width(), &None, false, "", false);
    }
    y += c.min_rect().height();
    y - r.top()
}

pub struct Wish {
    pub loading: bool,
    pub rows: Vec<(String, String)>,
    pub skus: Vec<String>,
}

/// What's on someone's wishlist: its id is in their profile, and each product's picture comes with it.
pub fn wish(app: &mut App, uid: crate::state::Id) -> Wish {
    let Some(list) = crate::ui::shop::wish::id_of(app, uid) else { return Wish { loading: true, rows: Vec::new(), skus: Vec::new() } };
    let Some(list) = list else { return Wish { loading: false, rows: Vec::new(), skus: Vec::new() } };
    let key = format!("wishlist:{list}");
    if !app.keyed.contains_key(&key) {
        app.keyed.insert(key.clone(), None);
        app.rest("GET", format!("/wishlists/{list}?source=user_profile"), None, crate::net::Tag::Keyed(key.clone()));
    }
    let got = app.keyed.get(&key).cloned().flatten();
    let skus: Vec<String> = match &got {
        Some(Ok(v)) => crate::ui::shop::wish::skus(v),
        _ => Vec::new(),
    };
    let rows = skus.iter().filter_map(|s| app.product(s)).map(|p| (p.name.clone(), p.still())).collect();
    Wish { loading: got.is_none(), rows, skus }
}

/// A wishlist in `r` from its top, as tall as it comes out, and whether Explore the Shop was clicked.
pub fn paint_wishlist(ui: &mut Ui, r: Rect, w: &Wish, ink: Color32) -> (f32, bool) {
    if w.loading {
        motion::spinner(&mut ui.new_child(UiBuilder::new().max_rect(Rect::from_min_size(pos2(r.center().x - 12.0, r.top() + 24.0), vec2(24.0, 24.0)))), 24.0, ink);
        return (80.0, false);
    }
    if w.rows.is_empty() {
        let c = r.center().x;
        text::paint(ui.painter(), pos2(c, r.top() + 72.0), Align2::CENTER_CENTER, "No hearts yet \u{1F494}", medium(16.0), ink, r.width());
        let g = ui.painter().layout("Browse the Shop and heart the items you love to add them here.".into(), reg(14.0), ink, (r.width() - 32.0).min(380.0));
        let gh = g.size().y;
        ui.painter().galley(pos2(c - g.size().x / 2.0, r.top() + 96.0), g.clone(), ink);
        let label = "Explore the Shop";
        let lw = ui.painter().layout_no_wrap(label.into(), medium(14.0), Color32::WHITE).size().x;
        let b = Rect::from_center_size(pos2(c, r.top() + 96.0 + gh + 36.0), vec2(lw + 56.0, 36.0));
        let resp = ui.interact(b, ui.id().with("wish_explore"), Sense::click());
        ui.painter().rect_filled(b, CornerRadius::same(8), if resp.hovered() { crate::theme::pal().green.gamma_multiply(0.85) } else { crate::theme::pal().green });
        icons::draw(ui.painter(), Icon::Shop, Rect::from_center_size(pos2(b.left() + 22.0, b.center().y), vec2(16.0, 16.0)), Color32::WHITE);
        ui.painter().text(pos2(b.left() + 38.0, b.center().y), Align2::LEFT_CENTER, label, medium(14.0), Color32::WHITE);
        mark(ui, "wish:explore", b);
        if resp.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        return (96.0 + gh + 72.0, resp.clicked());
    }
    let cw = ((r.width() - 12.0) / 2.0).max(120.0);
    for (i, (name, still)) in w.rows.iter().enumerate() {
        let c = Rect::from_min_size(pos2(r.left() + (i % 2) as f32 * (cw + 12.0), r.top() + (i / 2) as f32 * 112.0), vec2(cw, 100.0));
        ui.painter().rect_filled(c, CornerRadius::same(8), faint(31));
        text::image(&ui.painter().with_clip_rect(c), still, Rect::from_min_size(c.min + vec2(8.0, 8.0), vec2(84.0, 84.0)));
        text::paint(ui.painter(), pos2(c.left() + 100.0, c.top() + 24.0), Align2::LEFT_CENTER, name, medium(14.0), ink, cw - 108.0);
        mark(ui, &format!("wish:{i}"), c);
    }
    (w.rows.len().div_ceil(2) as f32 * 112.0, false)
}

/// Explore the Shop: out of the profile and into the Shop.
pub fn explore(app: &mut App) {
    app.profed = None;
    app.full_profile = None;
    app.open_shop(crate::ui::shop::Page::Shop);
}

pub fn game_ids(ws: &[Widget]) -> Vec<String> {
    ws.iter().flat_map(|w| w.games.iter().map(|g| g.id.clone())).collect()
}

pub fn want_game_icons(app: &mut App, ws: &[Widget]) {
    let ids = game_ids(ws);
    want_icons(app, &ids);
    want_games(app, &ids);
}

/// A profile's widgets as cards: each with its title and the games' covers and names.
pub fn paint_widgets(ui: &mut Ui, store: &crate::state::Store, games: &Map<String, Option<Info>>, r: Rect, ws: &[Widget], ink: Color32) -> f32 {
    let mut y = r.top();
    for w in ws {
        ui.painter().text(pos2(r.left(), y + 8.0), Align2::LEFT_CENTER, w.slot.title(), medium(12.0), ink.gamma_multiply(0.88));
        y += 24.0;
        let per = (((r.width() + 8.0) / 64.0) as usize).max(1);
        for (i, g) in w.games.iter().enumerate() {
            let cr = Rect::from_min_size(pos2(r.left() + (i % per) as f32 * 64.0, y + (i / per) as f32 * 110.0), vec2(56.0, 75.0));
            ui.painter().rect_filled(cr, CornerRadius::same(8), faint(21));
            if let Some(u) = cover_url(games, &store.app_icons, &g.id, 128) {
                text::image(&ui.painter().with_clip_rect(cr), &u, cr);
            }
            ui.painter().rect_stroke(cr, CornerRadius::same(8), Stroke::new(1.0, faint(31)), egui::StrokeKind::Inside);
            text::paint(ui.painter(), pos2(cr.left(), cr.bottom() + 10.0), Align2::LEFT_CENTER, game_name(games, g), reg(12.0), ink, 56.0);
            mark(ui, &format!("profile_game:{}", g.id), cr);
        }
        y += w.games.len().div_ceil(per) as f32 * 110.0 + 12.0;
    }
    y - r.top()
}

fn widget_of<'a>(list: &'a [Widget], s: Slot) -> Option<&'a Widget> {
    list.iter().find(|w| w.slot == s)
}

fn board(app: &mut App, ed: &mut Editor, ui: &mut Ui, r: Rect, ink: Color32) -> f32 {
    let order = [Some(Slot::Favorite), Some(Slot::Played), None, Some(Slot::Current), Some(Slot::Want), None];
    let cols = if r.width() >= 2.0 * CELL_MIN + 16.0 { 2 } else { 1 };
    let rows = order.len().div_ceil(cols);
    let ch = 99.0;
    let height = 76.0 + rows as f32 * (ch + 16.0) + 8.0 + 32.0;
    let mut y = r.top() + ((r.height() - height) / 2.0).max(24.0);
    mark(ui, "profed_board_prompt", Rect::from_min_size(pos2(r.left(), y), vec2(r.width(), 20.0)));
    ui.painter().text(pos2(r.center().x, y + 10.0), Align2::CENTER_CENTER, "Customize your profile with Widgets", medium(16.0), ink);
    ui.painter().text(pos2(r.center().x, y + 38.0), Align2::CENTER_CENTER, "Choose from our library of Widgets to share more\nabout yourself and your interests", reg(14.0), ink.gamma_multiply(0.88));
    y += 76.0;
    let featured = remote(app, "featured", "/widget-configs/featured").and_then(|r| r.as_ref().ok()).cloned().unwrap_or(Value::Null);
    let apps = applications(&featured);
    let ids: Vec<String> = ed.draft.widgets.iter().flat_map(|w| w.games.iter().map(|g| g.id.clone()))
        .chain(apps.iter().filter_map(|a| a["id"].as_str().map(str::to_string)))
        .chain(Slot::ALL.into_iter().flat_map(preview_games).map(|id| id.to_string())).collect();
    want_icons(app, &ids);
    want_games(app, &game_ids(&ed.draft.widgets));
    let me = app.store.me;
    let idents = remote(app, "idents", &format!("/users/{me}/application-identities?with_profiles=true")).and_then(|r| r.as_ref().ok()).cloned().unwrap_or(Value::Null);
    let linked_ids: Vec<String> = idents.as_array().into_iter().flatten().filter_map(|i| i["application_id"].as_str().map(str::to_string)).collect();
    let mut linked = featured_tiles(apps).into_iter();
    let cw = ((r.width() - 16.0) / 2.0).max(CELL_MIN);
    let cw = if cols == 2 { cw } else { r.width() };
    for (i, s) in order.iter().enumerate() {
        let cell = Rect::from_min_size(pos2(r.left() + (i % cols) as f32 * (cw + 16.0), y + (i / cols) as f32 * (ch + 16.0)), vec2(cw, ch));
        match s {
            Some(slot) => slot_tile(app, ed, ui, cell, *slot, ink),
            None => match linked.next().flatten() {
                Some(a) => app_tile(app, ui, cell, a, linked_ids.iter().any(|l| Some(l.as_str()) == a["id"].as_str()), ink),
                None => {}
            },
        }
    }
    y += rows as f32 * (ch + 16.0) + 8.0;
    let b = Rect::from_center_size(pos2(r.center().x, y + 16.0), vec2(140.0, 32.0));
    let resp = ui.interact(b, ui.id().with("browse_widgets"), Sense::click());
    ui.painter().rect(b, CornerRadius::same(8), ink.gamma_multiply(if resp.hovered() { 0.14 } else { 0.08 }), Stroke::new(1.0, pal().border_subtle), egui::StrokeKind::Inside);
    ui.painter().text(b.center(), Align2::CENTER_CENTER, "Browse All Widgets", medium(14.0), ink);
    mark(ui, "browse_widgets", b);
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    if resp.clicked() {
        ed.dlg = Dlg::Browse;
    }
    y + 48.0 - r.top()
}

fn tile_frame(ui: &mut Ui, cell: Rect, id: &str) -> egui::Response {
    let resp = ui.interact(cell, ui.id().with(("widget_tile", id)), Sense::click());
    ui.painter().rect_filled(cell, CornerRadius::same(8), faint(if resp.hovered() { 51 } else { 31 }));
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    resp
}

fn plus(ui: &Ui, c: egui::Pos2, set: bool) {
    ui.painter().circle_filled(c, 12.0, if set { Color32::from_black_alpha(150) } else { Color32::WHITE.gamma_multiply(0.9) });
    icons::draw(ui.painter(), if set { Icon::Pencil } else { Icon::Plus }, Rect::from_center_size(c, vec2(14.0, 14.0)), if set { Color32::WHITE } else { Color32::from_gray(40) });
}

fn slot_tile(app: &mut App, ed: &mut Editor, ui: &mut Ui, cell: Rect, slot: Slot, ink: Color32) {
    let resp = tile_frame(ui, cell, slot.title());
    let w = widget_of(&ed.draft.widgets, slot);
    let n = match slot {
        Slot::Favorite | Slot::Current => 1,
        _ => 4,
    };
    let (left, top, cwid, chgt, gap) = slot_strip_layout(cell, n);
    let mut art = ui.new_child(UiBuilder::new().max_rect(cell));
    art.set_clip_rect(cell.intersect(ui.clip_rect()));
    for k in 0..n {
        let cr = Rect::from_min_size(pos2(left + k as f32 * (cwid + gap), top), vec2(cwid, chgt));
        let id = match w {
            Some(w) => w.games.get(k).map(|g| g.id.as_str()),
            None => preview_games(slot).get(k).copied(),
        };
        cover(&art, app, cr, id, None);
        if w.is_none() {
            art.painter().rect_filled(cr, CornerRadius::same(8), Color32::from_black_alpha(125));
            if let Some(id) = id {
                mark(ui, &format!("preview_cover:{id}"), cr);
            }
        }
    }
    if n == 1 {
        let bar_max = (cell.width() - cwid - 36.0).max(0.0);
        match w.and_then(|w| w.games.first()) {
            Some(g) => {
                text::paint(ui.painter(), pos2(left + cwid + 12.0, cell.top() + 36.0), Align2::LEFT_CENTER, game_name(&app.game_info, g), medium(14.0), ink, bar_max);
            }
            None => {
                for (k, bw) in [72.0f32, 114.0].into_iter().enumerate() {
                    ui.painter().rect_filled(Rect::from_min_size(pos2(left + cwid + 8.0, cell.top() + 34.0 + k as f32 * 20.0), vec2(bw.min(bar_max), 12.0)), CornerRadius::same(6), faint(31));
                }
            }
        }
    }
    let label_y = cell.top() + 84.0 - 14.0;
    let label = if w.is_some() { format!("{} ({})", slot.title(), w.map_or(0, |w| w.games.len())) } else { slot.title().to_string() };
    ui.painter().text(pos2(cell.center().x, label_y + 18.0), Align2::CENTER_CENTER, label, medium(16.0), ink);
    if w.is_none() || resp.hovered() {
        plus(ui, pos2(cell.center().x, cell.top() + 40.0), w.is_some());
    }
    mark(ui, &format!("widget:{}", slot.wire()), cell);
    if resp.clicked() {
        let games = w.map(|w| w.games.clone()).unwrap_or_default();
        ed.dlg = Dlg::Widget(Edit { slot, games, q: String::new() });
    }
}

fn app_tile(app: &mut App, ui: &mut Ui, cell: Rect, a: &Value, linked: bool, ink: Color32) {
    let name = a["name"].as_str().or(a["application"]["name"].as_str()).unwrap_or("Game");
    let id = a["application_id"].as_str().or(a["id"].as_str()).unwrap_or("");
    let resp = tile_frame(ui, cell, id);
    for (k, bw) in [45.0f32, 90.0].into_iter().enumerate() {
        ui.painter().rect_filled(Rect::from_min_size(pos2(cell.left() + 16.0, cell.top() + 16.0 + k as f32 * 20.0), vec2(bw, if k == 0 { 12.0 } else { 1.0 })), CornerRadius::same(6), faint(31));
    }
    for k in 0..6 {
        ui.painter().rect_filled(Rect::from_min_size(pos2(cell.left() + 16.0 + (k % 3) as f32 * 33.0, cell.top() + 45.0 + (k / 3) as f32 * 23.0), vec2(25.0, 15.0)), CornerRadius::same(4), faint(31));
    }
    let art = featured_art_rect(cell);
    let art_cr = CornerRadius { nw: 0, ne: 8, sw: 0, se: 8 };
    let has_art = id.parse::<u64>().ok().and_then(|_| game_art(app, id, None)).is_some();
    if let Some(u) = id.parse::<u64>().ok().and_then(|_| game_art(app, id, None)) {
        paint_cover(ui, &u, art, art_cr);
        paint_scrim(ui, art, art_cr, 165, 95);
    }
    ui.painter().rect_filled(cell, CornerRadius::same(8), Color32::from_black_alpha(48));
    mark(ui, &format!("widget_app_art:{id}"), art);
    let label_ink = if has_art { Color32::WHITE } else { ink };
    icons::draw(ui.painter(), Icon::Link, Rect::from_center_size(pos2(cell.center().x, cell.top() + 34.0), vec2(24.0, 24.0)), label_ink);
    text::paint(ui.painter(), pos2(cell.center().x, cell.top() + 66.0), Align2::CENTER_CENTER, name, medium(16.0), label_ink, (cell.width() - 16.0).max(0.0));
    mark(ui, &format!("widget_app:{id}"), cell);
    if linked {
        if resp.on_hover_text(format!("Add {name} Widget")).clicked() {
            app.toast(format!("{name} is linked. Its widget shows up on your board once it has stats."));
        }
    } else if resp.on_hover_text(format!("Link your {name} account to add widget")).clicked() {
        app.settings_page = Some(crate::ui::settings::Page::Apps);
        app.profed = None;
    }
}

fn parse_autocomplete(v: &Value) -> Vec<GameChoice> {
    v.as_array()
        .into_iter()
        .flatten()
        .filter_map(|g| {
            let id = g["id"].as_str().map(str::to_string).or_else(|| g["id"].as_u64().map(|n| n.to_string()))?;
            let name = g["name"].as_str().unwrap_or("").trim();
            if id.is_empty() || name.is_empty() {
                return None;
            }
            let icon = g["icon"].as_str().filter(|s| !s.is_empty()).map(str::to_string);
            Some(GameChoice { id, name: name.to_string(), icon })
        })
        .collect()
}

fn catalog_choices_with(ctx: &egui::Context, now: std::time::Instant, load: impl FnOnce() -> Vec<GameChoice>) -> Arc<Vec<GameChoice>> {
    let key = egui::Id::new("profed_game_catalog");
    if let Some((at, cached)) = ctx.data(|d| d.get_temp::<(std::time::Instant, Arc<Vec<GameChoice>>)>(key))
        && (!cached.is_empty() || now.saturating_duration_since(at) < std::time::Duration::from_secs(10))
    {
        return cached;
    }
    let list = Arc::new(load());
    ctx.data_mut(|d| d.insert_temp(key, (now, list.clone())));
    list
}

fn catalog_choices(ctx: &egui::Context) -> Arc<Vec<GameChoice>> {
    catalog_choices_with(ctx, std::time::Instant::now(), || {
        crate::games::cached_catalog()
            .into_iter()
            .map(|(id, name, icon)| GameChoice { id: id.to_string(), name, icon })
            .collect()
    })
}

fn push_choice(out: &mut Vec<GameChoice>, id: String, name: String, icon: Option<String>) {
    if let Some(existing) = out.iter_mut().find(|g| g.id == id) {
        if existing.icon.is_none() {
            existing.icon = icon;
        }
        if existing.name.is_empty() {
            existing.name = name;
        }
        return;
    }
    out.push(GameChoice { id, name, icon });
}

fn merge_game_choices(
    q: &str,
    selected: &[(String, String)],
    suggested: &[(String, String)],
    remote: &[GameChoice],
    catalog: &[GameChoice],
    allow_catalog_browse: bool,
    limit: usize,
) -> Vec<GameChoice> {
    let mut out = Vec::new();
    let q = q.trim().to_lowercase();
    if q.is_empty() {
        for (id, name) in selected {
            push_choice(&mut out, id.clone(), name.clone(), None);
        }
        for (id, name) in suggested {
            push_choice(&mut out, id.clone(), name.clone(), None);
        }
        if allow_catalog_browse && suggested.is_empty() {
            for g in catalog {
                if out.len() >= limit.max(selected.len()) {
                    break;
                }
                push_choice(&mut out, g.id.clone(), g.name.clone(), g.icon.clone());
            }
        }
        return out;
    }
    for (id, name) in selected {
        if name.to_lowercase().contains(&q) {
            push_choice(&mut out, id.clone(), name.clone(), None);
        }
    }
    for prefix in [true, false] {
        for (id, name) in suggested {
            let low = name.to_lowercase();
            let hit = if prefix { low.starts_with(&q) } else { !low.starts_with(&q) && low.contains(&q) };
            if hit {
                push_choice(&mut out, id.clone(), name.clone(), None);
            }
        }
    }
    for g in remote {
        push_choice(&mut out, g.id.clone(), g.name.clone(), g.icon.clone());
    }
    let cap = limit.max(selected.len());
    for prefix in [true, false] {
        for g in catalog {
            if out.len() >= cap {
                break;
            }
            let low = g.name.to_lowercase();
            let hit = if prefix { low.starts_with(&q) } else { !low.starts_with(&q) && low.contains(&q) };
            if hit {
                push_choice(&mut out, g.id.clone(), g.name.clone(), g.icon.clone());
            }
        }
    }
    out.truncate(cap);
    out
}

fn frame() -> Frame {
    Frame::new().fill(pal().bg_secondary).corner_radius(12).stroke(Stroke::new(1.0, faint(51)))
}

pub fn dialog(app: &mut App, ed: &mut Editor, ctx: &egui::Context) {
    let sugg_res = remote(app, "suggested", SUGGESTED).cloned();
    let suggested_loaded = sugg_res.is_some();
    let sugg = sugg_res.and_then(|r| r.ok()).unwrap_or(Value::Null);
    let Dlg::Widget(e) = &mut ed.dlg else { return };
    let suggested = suggested_ids(&sugg);
    let nq = crate::ui::composer::game_query(&e.q);
    if !nq.is_empty() {
        crate::ui::composer::game_search(app, ctx, &nq);
    }
    let exact_key = format!("games:{nq}");
    let searching = !nq.is_empty() && matches!(app.keyed.get(&exact_key), None | Some(None));
    let remote_hits: Vec<GameChoice> = if nq.is_empty() {
        Vec::new()
    } else if let Some(Some(Ok(v))) = app.keyed.get(&exact_key) {
        parse_autocomplete(v)
    } else {
        (1..nq.len())
            .rev()
            .filter(|n| nq.is_char_boundary(*n))
            .find_map(|n| match app.keyed.get(&format!("games:{}", &nq[..n])) {
                Some(Some(Ok(v))) => Some(parse_autocomplete(v).into_iter().filter(|g| g.name.to_lowercase().contains(&nq)).collect()),
                _ => None,
            })
            .unwrap_or_default()
    };
    let allow_catalog_browse = suggested_loaded && suggested.is_empty();
    let catalog = if !nq.is_empty() || allow_catalog_browse { catalog_choices(ctx) } else { Arc::default() };
    let selected_rows: Vec<(String, String)> = e.games.iter().map(|g| (g.id.clone(), game_name(&app.game_info, g).to_string())).collect();
    let suggested_rows: Vec<(String, String)> = suggested
        .iter()
        .filter_map(|id| match app.game_info.get(id) {
            Some(Some(i)) => Some((id.clone(), i.name.clone())),
            _ => None,
        })
        .collect();
    let loading_suggested = !suggested_loaded || (!suggested.is_empty() && suggested_rows.is_empty());
    let choices = merge_game_choices(&nq, &selected_rows, &suggested_rows, &remote_hits, &catalog, allow_catalog_browse, SEARCH_LIMIT);
    let ids: Vec<String> = suggested
        .iter()
        .cloned()
        .chain(e.games.iter().map(|g| g.id.clone()))
        .chain(choices.iter().map(|g| g.id.clone()))
        .collect();
    want_icons(app, &ids);
    want_games(app, &ids);
    let (mut save, mut close) = (false, false);
    let max = e.slot.max();
    let screen = ctx.content_rect();
    let w = 520.0f32.min(screen.width() - 48.0);
    let m = motion::Modal::new("profed_widget".into()).frame(frame().inner_margin(24)).show(ctx, |ui| {
        ui.set_width(w - 48.0);
        let area = ui.max_rect();
        ui.painter().text(pos2(area.left(), area.top() + 12.0), Align2::LEFT_CENTER, e.slot.title(), semi(20.0), pal().header_primary);
        ui.painter().text(pos2(area.left(), area.top() + 40.0), Align2::LEFT_CENTER, format!("{} of {max}", e.games.len()), reg(14.0), pal().header_secondary);
        let cb = Rect::from_min_size(pos2(area.right() - 32.0, area.top()), vec2(32.0, 32.0));
        close |= round_icon(ui, cb, Icon::Close, "Close", false).clicked();
        ui.add_space(60.0);
        let r = ui.add(egui::TextEdit::singleline(&mut e.q).hint_text("Search games").desired_width(f32::INFINITY).font(field_font(ui.ctx(), 16.0)));
        mark(ui, "widget:search", r.rect);
        ui.add_space(8.0);
        egui::ScrollArea::vertical().max_height((screen.height() - 360.0).clamp(120.0, 340.0)).show(ui, |ui| {
            for g in &choices {
                let on = e.games.iter().any(|x| x.id == g.id);
                let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 56.0), Sense::click());
                if resp.hovered() || on {
                    ui.painter().rect_filled(r, CornerRadius::same(8), faint(if on { 41 } else { 21 }));
                    ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                }
                cover(ui, app, Rect::from_min_size(r.min + vec2(8.0, 8.0), vec2(30.0, 40.0)), Some(&g.id), g.icon.as_deref());
                text::paint(ui.painter(), pos2(r.left() + 50.0, r.center().y), Align2::LEFT_CENTER, &g.name, medium(16.0), pal().header_primary, r.width() - 110.0);
                icons::draw(ui.painter(), if on { Icon::Check } else { Icon::Plus }, Rect::from_center_size(pos2(r.right() - 24.0, r.center().y), vec2(18.0, 18.0)), pal().header_primary);
                mark(ui, &format!("widget_game:{}", g.id), r);
                if resp.clicked() {
                    if on {
                        e.games.retain(|x| x.id != g.id);
                    } else if e.games.len() < max {
                        e.games.push(Game { id: g.id.clone(), name: g.name.clone(), comment: None, tags: Vec::new() });
                    } else if max == 1 {
                        e.games = vec![Game { id: g.id.clone(), name: g.name.clone(), comment: None, tags: Vec::new() }];
                    }
                }
            }
            if choices.is_empty() {
                let msg = if searching {
                    "Searching games..."
                } else if !nq.is_empty() {
                    "No games found."
                } else if loading_suggested {
                    "Loading games..."
                } else {
                    "Search above to find and add any game."
                };
                ui.label(egui::RichText::new(msg).font(reg(14.0)).color(pal().header_secondary));
            }
        });
        ui.add_space(16.0);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let b = crate::ui::button(ui, "Save", pal().blurple, 100.0);
            mark(ui, "widget:save", b.rect);
            save = b.clicked();
            close |= crate::ui::grey_button(ui, "Cancel", 100.0).clicked();
        });
    });
    if save {
        let (slot, games) = (e.slot, e.games.clone());
        let list = &mut ed.draft.widgets;
        match list.iter().position(|w| w.slot == slot) {
            Some(i) if games.is_empty() => {
                list.remove(i);
            }
            Some(i) => list[i].games = games,
            None if !games.is_empty() => list.push(Widget { id: None, slot, games }),
            None => {}
        }
        ed.dlg = Dlg::None;
    } else if close || m.should_close() {
        ed.dlg = Dlg::None;
    }
}

pub fn browse(app: &mut App, ed: &mut Editor, ctx: &egui::Context) {
    let dev = remote(app, "dev_widgets", "/widget-configs/developer").and_then(|r| r.as_ref().ok()).cloned().unwrap_or(Value::Null);
    let featured = remote(app, "featured", "/widget-configs/featured").and_then(|r| r.as_ref().ok()).cloned().unwrap_or(Value::Null);
    let (mut close, mut pick) = (false, None);
    let screen = ctx.content_rect();
    let w = 560.0f32.min(screen.width() - 48.0);
    let m = motion::Modal::new("profed_browse".into()).frame(frame().inner_margin(24)).show(ctx, |ui| {
        ui.set_width(w - 48.0);
        let area = ui.max_rect();
        ui.painter().text(pos2(area.left(), area.top() + 12.0), Align2::LEFT_CENTER, "Browse All Widgets", semi(20.0), pal().header_primary);
        let cb = Rect::from_min_size(pos2(area.right() - 32.0, area.top()), vec2(32.0, 32.0));
        close |= round_icon(ui, cb, Icon::Close, "Close", false).clicked();
        ui.add_space(48.0);
        egui::ScrollArea::vertical().max_height((screen.height() - 220.0).clamp(160.0, 420.0)).show(ui, |ui| {
            ui.label(egui::RichText::new("Games").font(medium(14.0)).color(pal().header_secondary));
            ui.add_space(8.0);
            for s in Slot::ALL {
                let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 48.0), Sense::click());
                if resp.hovered() {
                    ui.painter().rect_filled(r, CornerRadius::same(8), faint(31));
                    ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                }
                ui.painter().text(pos2(r.left() + 12.0, r.center().y), Align2::LEFT_CENTER, s.title(), medium(16.0), pal().header_primary);
                mark(ui, &format!("browse:{}", s.wire()), r);
                if resp.clicked() {
                    pick = Some(s);
                }
            }
            for (title, list) in [("Linked accounts", &featured), ("From developers", &dev)] {
                let rows = applications(list);
                if rows.is_empty() {
                    continue;
                }
                ui.add_space(12.0);
                ui.label(egui::RichText::new(title).font(medium(14.0)).color(pal().header_secondary));
                ui.add_space(8.0);
                for a in rows {
                    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 40.0), Sense::hover());
                    ui.painter().text(pos2(r.left() + 12.0, r.center().y), Align2::LEFT_CENTER, a["name"].as_str().unwrap_or("Widget"), reg(16.0), pal().header_primary);
                }
            }
        });
    });
    if let Some(s) = pick {
        let games = widget_of(&ed.draft.widgets, s).map(|w| w.games.clone()).unwrap_or_default();
        ed.dlg = Dlg::Widget(Edit { slot: s, games, q: String::new() });
    } else if close || m.should_close() {
        ed.dlg = Dlg::None;
    }
    let _ = sid;
}

#[cfg(test)]
mod tests {
    #[test]
    fn games_come_back_with_a_name_and_a_cover_hash_or_url() {
        let v = serde_json::json!([
            {"id": "11", "name": "The Last of Us Part II", "media": {"cover": {"type": "hash", "value": "abc"}}},
            {"id": "12", "name": "Other", "media": {"cover": {"type": "url", "value": "https://example.test/c.png"}}},
            {"id": "13", "name": "No art"}
        ]);
        let games = super::parse_games(&v);
        assert_eq!(games[0].1.name, "The Last of Us Part II");
        assert!(games[0].1.cover.as_deref().unwrap().ends_with("/app-icons/11/abc.png?size=256"));
        assert_eq!(games[1].1.cover.as_deref(), Some("https://example.test/c.png"));
        assert!(games[2].1.cover.is_none());
    }

    #[test]
    fn suggested_games_are_two_lists_of_ids() {
        let v = serde_json::json!({"suggested_games": ["1", 2], "suggested_wishlist_games": ["2", "3"]});
        assert_eq!(super::suggested_ids(&v), ["1", "2", "3"]);
        assert!(super::suggested_ids(&serde_json::json!([{"id": "1"}])).is_empty());
    }

    #[test]
    fn featured_tiles_keep_the_reference_games_when_other_apps_are_returned() {
        let apps = serde_json::json!([
            {"id": "1346069614634864772", "name": "Marvel Rivals"},
            {"id": "672188101707169852", "name": "Another game"},
            {"id": "1323482066758930452", "name": "Wuthering Waves"}
        ]);
        let tiles = super::featured_tiles(apps.as_array().unwrap());
        assert_eq!(tiles[0].unwrap()["name"], "Marvel Rivals");
        assert_eq!(tiles[1].unwrap()["name"], "Wuthering Waves");
        let tiles = super::featured_tiles(&apps.as_array().unwrap()[1..]);
        assert!(tiles[0].is_none());
        assert_eq!(tiles[1].unwrap()["name"], "Wuthering Waves");
    }

    #[test]
    fn featured_widget_response_keeps_its_applications() {
        let response = serde_json::json!({"applications": [
            {"id": "1", "name": "Marvel Rivals", "cover_image": "cover"},
            {"id": "2", "name": "Wuthering Waves"}
        ], "configs": {"1": [], "2": []}});
        let apps = super::applications(&response);
        assert_eq!(apps.len(), 2);
        assert_eq!(apps[0]["id"], "1");
        assert_eq!(apps[1]["name"], "Wuthering Waves");
    }

    #[test]
    fn slot_strip_fits_four_covers_inside_narrow_and_wide_tiles() {
        for width in [150.0, 216.0, 280.0] {
            let cell = egui::Rect::from_min_size(egui::pos2(10.0, 20.0), egui::vec2(width, 99.0));
            let (left, top, cwid, chgt, gap) = super::slot_strip_layout(cell, 4);
            let first = egui::Rect::from_min_size(egui::pos2(left, top), egui::vec2(cwid, chgt));
            let last = egui::Rect::from_min_size(egui::pos2(left + 3.0 * (cwid + gap), top), egui::vec2(cwid, chgt));
            assert!(first.left() >= cell.left() + 7.9, "width={width} first={first:?}");
            assert!(last.right() <= cell.right() - 7.9, "width={width} last={last:?}");
            assert!(((first.left() - cell.left()) - (cell.right() - last.right())).abs() < 0.01);
            assert!(first.top() >= cell.top() + 7.9 && first.bottom() <= cell.bottom());
            assert!(cwid > 20.0 && chgt > 20.0 && gap >= 4.0);
        }
    }

    #[test]
    fn featured_art_fills_full_tile_height_and_preserves_aspect_ratio() {
        let cell = egui::Rect::from_min_size(egui::pos2(20.0, 40.0), egui::vec2(220.0, 99.0));
        let art = super::featured_art_rect(cell);
        assert_eq!(art.top(), cell.top());
        assert_eq!(art.bottom(), cell.bottom());
        assert_eq!(art.right(), cell.right());
        assert_eq!(art.width(), 99.0);

        let uv_sq = crate::ui::text::cover_uv(egui::vec2(256.0, 256.0), art.size());
        assert!((uv_sq.width() - 1.0).abs() < 1e-5 && (uv_sq.height() - 1.0).abs() < 1e-5);
        let uv_wide = crate::ui::text::cover_uv(egui::vec2(512.0, 256.0), art.size());
        assert!((uv_wide.width() - 0.5).abs() < 1e-5 && (uv_wide.height() - 1.0).abs() < 1e-5);
        let uv_tall = crate::ui::text::cover_uv(egui::vec2(256.0, 512.0), art.size());
        assert!((uv_tall.width() - 1.0).abs() < 1e-5 && (uv_tall.height() - 0.5).abs() < 1e-5);
    }

    #[test]
    fn merge_game_choices_prioritizes_suggested_and_falls_back_to_catalog() {
        let catalog = vec![
            super::GameChoice { id: "10".into(), name: "Elden Ring".into(), icon: Some("ic10".into()) },
            super::GameChoice { id: "11".into(), name: "Hollow Knight".into(), icon: Some("ic11".into()) },
        ];
        let suggested = vec![("1".into(), "Factorio".into())];
        let selected = vec![("2".into(), "Celeste".into())];

        // Non-empty suggested prioritizes selected + suggested when query is empty.
        let with_sugg = super::merge_game_choices("", &selected, &suggested, &[], &catalog, false, 40);
        let ids: Vec<&str> = with_sugg.iter().map(|g| g.id.as_str()).collect();
        assert_eq!(ids, vec!["2", "1"]);

        // While suggested-games or its game_info is still loading, catalog browse stays suppressed.
        let while_loading = super::merge_game_choices("", &selected, &[], &[], &catalog, false, 40);
        let ids: Vec<&str> = while_loading.iter().map(|g| g.id.as_str()).collect();
        assert_eq!(ids, vec!["2"]);

        // Accounts without play history fall back to browsing the catalog once suggested resolves empty.
        let no_history = super::merge_game_choices("", &[], &[], &[], &catalog, true, 40);
        let ids: Vec<&str> = no_history.iter().map(|g| g.id.as_str()).collect();
        assert_eq!(ids, vec!["10", "11"]);
    }

    #[test]
    fn merge_game_choices_combines_remote_and_catalog_deduping_with_icons() {
        let selected = vec![("1".into(), "Super Mario".into())];
        let suggested = vec![("2".into(), "Marvel Rivals".into()), ("3".into(), "Super Meat Boy".into())];
        let remote = vec![
            super::GameChoice { id: "2".into(), name: "Marvel Rivals".into(), icon: Some("rm2".into()) },
            super::GameChoice { id: "4".into(), name: "Counter-Strike 2".into(), icon: Some("rm4".into()) },
        ];
        let catalog = vec![
            super::GameChoice { id: "5".into(), name: "Supermarket Simulator".into(), icon: Some("cat5".into()) },
            super::GameChoice { id: "6".into(), name: "The Super Game".into(), icon: Some("cat6".into()) },
            super::GameChoice { id: "4".into(), name: "Counter-Strike 2".into(), icon: None },
        ];

        let out = super::merge_game_choices("super", &selected, &suggested, &remote, &catalog, false, 40);
        let ids: Vec<&str> = out.iter().map(|g| g.id.as_str()).collect();
        // Selected match -> suggested match -> remote hits (including alias match) -> catalog prefix -> catalog substring.
        assert_eq!(ids, vec!["1", "3", "2", "4", "5", "6"]);
        assert_eq!(out[2].icon.as_deref(), Some("rm2"));
        assert_eq!(out[3].icon.as_deref(), Some("rm4"));
        assert_eq!(out[4].icon.as_deref(), Some("cat5"));
    }

    #[test]
    fn scrim_alpha_preserves_zero_feather_fringe_and_interpolates_interior() {
        assert_eq!(super::scrim_alpha(165, 95, 0.0, 0), 0);
        assert_eq!(super::scrim_alpha(165, 95, 0.5, 0), 0);
        assert_eq!(super::scrim_alpha(165, 95, 1.0, 0), 0);
        assert_eq!(super::scrim_alpha(165, 95, 0.0, 255), 165);
        assert_eq!(super::scrim_alpha(165, 95, 0.5, 255), 130);
        assert_eq!(super::scrim_alpha(165, 95, 1.0, 255), 95);
    }

    #[test]
    fn parse_autocomplete_reads_ids_names_and_icons() {
        let v = serde_json::json!([
            {"id": "7100", "name": "Mockcord Quest", "icon": "abc"},
            {"id": 9001, "name": "Mock Racers", "icon": null},
            {"id": "", "name": "Missing Id"},
            {"id": "99", "name": ""}
        ]);
        let parsed = super::parse_autocomplete(&v);
        assert_eq!(parsed.len(), 2);
        assert_eq!(parsed[0], super::GameChoice { id: "7100".into(), name: "Mockcord Quest".into(), icon: Some("abc".into()) });
        assert_eq!(parsed[1], super::GameChoice { id: "9001".into(), name: "Mock Racers".into(), icon: None });
    }

    #[test]
    fn catalog_choices_caches_empty_reads_during_cooldown() {
        let ctx = egui::Context::default();
        let t0 = std::time::Instant::now();
        let mut reads = 0;
        assert!(super::catalog_choices_with(&ctx, t0, || { reads += 1; Vec::new() }).is_empty());
        assert!(super::catalog_choices_with(&ctx, t0 + std::time::Duration::from_secs(5), || { reads += 1; Vec::new() }).is_empty());
        assert_eq!(reads, 1);
        let filled = super::catalog_choices_with(&ctx, t0 + std::time::Duration::from_secs(11), || {
            reads += 1;
            vec![super::GameChoice { id: "1".into(), name: "Hades".into(), icon: None }]
        });
        assert_eq!(reads, 2);
        assert_eq!(filled.len(), 1);
    }
}
