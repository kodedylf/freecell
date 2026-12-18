//! Card artwork: builds each card as SVG and rasterises it at the exact size
//! it will be shown, so it stays sharp at any window size.

use crate::game::Card;
use eframe::egui::{Color32, ColorImage};
use resvg::{tiny_skia, usvg};

/// Card height divided by width. The artwork is drawn on a 100 × 140 grid.
pub const ASPECT: f32 = 1.4;

pub struct Theme {
    pub table: Color32,
    /// Empty pile markers and hovered buttons.
    pub raised: Color32,
    pub text: Color32,
    pub muted: Color32,
    pub accent: Color32,
    pub on_accent: Color32,
    back: [&'static str; 2],
}

pub const THEMES: [Theme; 3] = [
    // Spruce
    Theme {
        table: Color32::from_rgb(0x17, 0x47, 0x42),
        raised: Color32::from_rgb(0x23, 0x58, 0x52),
        text: Color32::from_rgb(0xF1, 0xF5, 0xEF),
        muted: Color32::from_rgb(0xA3, 0xC0, 0xB7),
        accent: Color32::from_rgb(0xF4, 0xB4, 0x3F),
        on_accent: Color32::from_rgb(0x1B, 0x2B, 0x33),
        back: ["#F4B43F", "#DD8F22"],
    },
    // Midnight
    Theme {
        table: Color32::from_rgb(0x1E, 0x27, 0x3D),
        raised: Color32::from_rgb(0x2C, 0x38, 0x54),
        text: Color32::from_rgb(0xEE, 0xF1, 0xF8),
        muted: Color32::from_rgb(0xA2, 0xAE, 0xC8),
        accent: Color32::from_rgb(0x7F, 0xD1, 0xC0),
        on_accent: Color32::from_rgb(0x14, 0x24, 0x2E),
        back: ["#7FD1C0", "#4FA898"],
    },
    // Fog
    Theme {
        table: Color32::from_rgb(0xC9, 0xD3, 0xD6),
        raised: Color32::from_rgb(0xB8, 0xC5, 0xC9),
        text: Color32::from_rgb(0x1B, 0x2B, 0x33),
        muted: Color32::from_rgb(0x4A, 0x5E, 0x67),
        accent: Color32::from_rgb(0x2B, 0x50, 0xC8),
        on_accent: Color32::WHITE,
        back: ["#2B50C8", "#5577E2"],
    },
];

const PAPER: &str = "#FBFBF7";
const INK: &str = "#1B2B33";
const RED: &str = "#DB3A2B";
const GOLD: &str = "#F4B43F";
const SKIN: &str = "#F9D8C3";

/// Suit shapes on a 24 × 24 grid, in suit order.
const SUITS: [&str; 4] = [
    "M12 1.2C17 6.4 21.8 9.4 21.8 14a4.8 4.8 0 0 1-8.7 2.8c.2 2.5 1 4.4 2.7 6H8.2c1.7-1.6 2.5-3.5 2.7-6A4.8 4.8 0 0 1 2.2 14C2.2 9.4 7 6.4 12 1.2z",
    "M12 22C5 16.2 1.8 12.4 1.8 8.2A5.3 5.3 0 0 1 12 5.9 5.3 5.3 0 0 1 22.2 8.2C22.2 12.4 19 16.2 12 22z",
    "M12 1.6a4.9 4.9 0 0 1 4 7.7 4.9 4.9 0 1 1-2.9 7.6c.2 2.5 1 4.3 2.7 5.9H8.2c1.7-1.6 2.5-3.4 2.7-5.9A4.9 4.9 0 1 1 8 9.3a4.9 4.9 0 0 1 4-7.7z",
    "M12 1.2C14.4 5.3 17.3 8.9 20.8 12 17.3 15.1 14.4 18.7 12 22.8 9.6 18.7 6.7 15.1 3.2 12 6.7 8.9 9.6 5.3 12 1.2z",
];

pub fn rank_name(rank: u8) -> &'static str {
    ["A", "2", "3", "4", "5", "6", "7", "8", "9", "10", "J", "Q", "K"][rank as usize]
}

fn suit_at(suit: u8, cx: f32, cy: f32, size: f32, fill: &str) -> String {
    let (x, y, k) = (cx - size / 2.0, cy - size / 2.0, size / 24.0);
    let d = SUITS[suit as usize];
    format!(r#"<path transform="translate({x} {y}) scale({k})" d="{d}" fill="{fill}"/>"#)
}

fn court(rank: u8, c: &str) -> String {
    let eyes = |y: f32| {
        format!(
            r#"<path d="M40 {y}q3 2.6 6 0M54 {y}q3 2.6 6 0" fill="none" stroke="{c}" stroke-width="1.9" stroke-linecap="round"/>"#
        )
    };
    let shoulders = "M6 140C6 115 26 106 50 106S94 115 94 140z";
    match rank {
        10 => format!(
            r#"<path d="{shoulders}" fill="{c}"/>
            <path d="M50 106C74 106 94 115 94 140H50z" fill="{GOLD}"/>
            <rect x="30" y="60" width="40" height="46" rx="13" fill="{c}"/>
            <rect x="44" y="94" width="12" height="16" fill="{SKIN}"/>
            <rect x="36" y="64" width="28" height="38" rx="13.5" fill="{SKIN}"/>
            <path d="M36 80V64H64V80Q52 78 47 70 44 78 36 80z" fill="{c}"/>
            <path d="M28 110Q50 98 72 110L66 118 58 112 50 120 42 112 34 118z" fill="{PAPER}"/>
            <path d="M65 55Q69 41 88 39 87 54 71 61z" fill="{c}"/>
            <path d="M25 66Q25 50 48 50 73 50 77 63 64 70 25 66z" fill="{GOLD}"/>
            {}<path d="M46.500 94q3.500 2.500 7 0" fill="none" stroke="{c}" stroke-width="1.900" stroke-linecap="round"/>"#,
            eyes(85.0)
        ),
        11 => format!(
            r#"<path d="{shoulders}" fill="{GOLD}"/>
            <path d="M25 114C17 84 25 56 50 56S83 84 75 114Q62 119 61 104H39Q38 119 25 114z" fill="{c}"/>
            <rect x="44" y="94" width="12" height="16" fill="{SKIN}"/>
            <path d="M34 108Q50 102 66 108 62 126 50 126T34 108z" fill="{SKIN}"/>
            <ellipse cx="50" cy="83" rx="14.500" ry="18" fill="{SKIN}"/>
            <path d="M35 84Q33 62 50 62T65 84Q63 71 50 69 37 71 35 84z" fill="{c}"/>
            <path d="M39 106Q50 121 61 106" fill="none" stroke="{GOLD}" stroke-width="2.400"/><circle cx="50" cy="116" r="3" fill="{GOLD}"/>
            <path d="M33 63L30 47 41 54 50 43 59 54 70 47 67 63Q50 57 33 63z" fill="{GOLD}"/>
            <circle cx="30" cy="46" r="2.600" fill="{GOLD}"/><circle cx="50" cy="42" r="2.600" fill="{GOLD}"/><circle cx="70" cy="46" r="2.600" fill="{GOLD}"/>
            {}<path d="M46 93Q50 91 54 93 50 97.500 46 93z" fill="{c}"/>"#,
            eyes(84.0)
        ),
        _ => format!(
            r#"<path d="{shoulders}" fill="{c}"/>
            <path d="M26 110Q50 98 74 110L50 138z" fill="{GOLD}"/>
            <rect x="29" y="60" width="42" height="42" rx="12" fill="{c}"/>
            <rect x="35" y="62" width="30" height="38" rx="12" fill="{SKIN}"/>
            <path d="M33 86Q42 91 50 87 58 91 67 86V100Q67 122 50 125 33 122 33 100z" fill="{c}"/>
            <path d="M45 97q5 3.500 10 0" fill="none" stroke="{SKIN}" stroke-width="2.200" stroke-linecap="round"/>
            <path d="M30 70L26 48 39 58 50 43 61 58 74 48 70 70Q50 65 30 70z" fill="{GOLD}"/>
            <circle cx="26" cy="47" r="2.800" fill="{GOLD}"/><circle cx="50" cy="42" r="2.800" fill="{GOLD}"/><circle cx="74" cy="47" r="2.800" fill="{GOLD}"/>
            {}"#,
            eyes(79.0)
        ),
    }
}

pub fn face_svg(card: Card) -> String {
    let color = if card.is_red() { RED } else { INK };
    let (rank, suit) = (card.rank(), card.suit());
    let picture = match rank {
        0 => suit_at(suit, 50.0, 89.0, 74.0, color),
        10..=12 => court(rank, color),
        _ => suit_at(suit, 50.0, 90.0, 52.0, color),
    };
    let name = rank_name(rank);
    let spacing = if rank == 9 { -2.0 } else { 0.0 };
    let corner = suit_at(suit, 82.0, 19.0, 21.0, color);
    wrap(&format!(
        r##"<rect width="100" height="140" rx="8" fill="{PAPER}"/>
        <g clip-path="url(#card)">{picture}</g>
        <text x="8" y="29.500" font-size="31" letter-spacing="{spacing}" fill="{color}">{name}</text>{corner}
        <rect x=".4" y=".4" width="99.200" height="139.200" rx="7.600" fill="none" stroke="{INK}" stroke-opacity=".16" stroke-width=".8"/>"##
    ))
}

pub fn back_svg(theme: &Theme) -> String {
    let [base, petal] = theme.back;
    let mut leaves = String::new();
    for row in 0..6 {
        for col in 0..4 {
            let (x, y) = (8 + col * 21, 7 + row * 21);
            let d = if (row + col) % 2 == 0 {
                format!("M{x} {y}a21 21 0 0 1 21 21a21 21 0 0 1 -21 -21z")
            } else {
                format!("M{} {y}a21 21 0 0 1 -21 21a21 21 0 0 1 21 -21z", x + 21)
            };
            leaves += &format!(r#"<path d="{d}" fill="{petal}"/>"#);
        }
    }
    wrap(&format!(
        r#"<rect width="100" height="140" rx="8" fill="{PAPER}"/>
        <rect x="3.500" y="3.500" width="93" height="133" rx="5" fill="{base}"/>{leaves}
        <rect x=".4" y=".4" width="99.200" height="139.200" rx="7.600" fill="none" stroke="{INK}" stroke-opacity=".16" stroke-width=".8"/>"#
    ))
}

/// A lone white suit, tinted when drawn, marking an empty foundation.
fn marker_svg(suit: u8) -> String {
    wrap(&suit_at(suit, 50.0, 70.0, 46.0, "#FFF"))
}

fn wrap(body: &str) -> String {
    format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 140" width="100" height="140" font-family="Card" font-weight="700"><defs><clipPath id="card"><rect width="100" height="140" rx="8"/></clipPath></defs>{body}</svg>"#
    )
}

/// Hands the one embedded typeface to the SVG renderer.
struct CardFont;

impl usvg::FontResolver for CardFont {
    fn select_font(&self, _: &usvg::Font) -> Option<usvg::FontKey> {
        Some(usvg::FontKey(0))
    }
    fn select_fallback(
        &self,
        _: char,
        _: &usvg::Font,
        _: &[usvg::FontKey],
    ) -> Option<usvg::FontKey> {
        None
    }
    fn load(&self, _: usvg::FontKey) -> Option<usvg::FontData> {
        let font: &'static [u8] = include_bytes!("../assets/fonts/FiraSansCondensed-Bold.ttf");
        Some(usvg::FontData::new(font, 0))
    }
}

pub fn rasterise(svg: &str, width: u32, height: u32) -> ColorImage {
    let resolvers = usvg::Resolvers { font: &CardFont, ..Default::default() };
    let tree = usvg::Tree::from_str(svg, &usvg::Options::default(), &resolvers)
        .expect("built-in artwork is valid SVG");
    let mut pixmap = tiny_skia::Pixmap::new(width, height).expect("card size is never zero");
    let scale = tiny_skia::Transform::from_scale(width as f32 / 100.0, height as f32 / 140.0);
    resvg::render(&tree, scale, &mut pixmap.as_mut());
    ColorImage::from_rgba_premultiplied([width as usize, height as usize], pixmap.data())
}

/// All 52 faces in card order, then the back, then the four foundation markers.
pub fn render_deck(theme: &Theme, width: u32, height: u32) -> Vec<ColorImage> {
    let mut svgs: Vec<String> = (0..52).map(|i| face_svg(Card(i))).collect();
    svgs.push(back_svg(theme));
    svgs.extend((0..4).map(marker_svg));
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get());
    std::thread::scope(|scope| {
        let workers: Vec<_> = svgs
            .chunks(svgs.len().div_ceil(threads))
            .map(|chunk| {
                scope.spawn(move || {
                    chunk.iter().map(|s| rasterise(s, width, height)).collect::<Vec<_>>()
                })
            })
            .collect();
        workers.into_iter().flat_map(|w| w.join().expect("card rendering panicked")).collect()
    })
}
