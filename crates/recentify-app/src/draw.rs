//! 팝업을 직접 그릴 때 쓰는 도구. 색은 시스템 색만 쓰므로 라이트·다크 모드를 따로 다루지 않는다.
//! 좌표는 위에서 아래로 세는(뒤집힌) 뷰를 기준으로 한다.

use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::AnyThread;
use objc2_app_kit::{
    NSAttributedStringNSStringDrawing, NSBezierPath, NSColor, NSFont, NSFontAttributeName, NSFontWeightMedium,
    NSFontWeightRegular, NSFontWeightSemibold, NSForegroundColorAttributeName, NSLineBreakMode,
    NSMutableParagraphStyle, NSParagraphStyleAttributeName, NSTextAlignment,
};
use objc2_foundation::{NSDictionary, NSMutableAttributedString, NSPoint, NSRange, NSRect, NSSize, NSString};

pub type Text = Retained<NSMutableAttributedString>;

pub fn regular(size: f64) -> Retained<NSFont> {
    NSFont::systemFontOfSize_weight(size, unsafe { NSFontWeightRegular })
}

pub fn medium(size: f64) -> Retained<NSFont> {
    NSFont::systemFontOfSize_weight(size, unsafe { NSFontWeightMedium })
}

pub fn semibold(size: f64) -> Retained<NSFont> {
    NSFont::systemFontOfSize_weight(size, unsafe { NSFontWeightSemibold })
}

/// 숫자 너비가 같은 글꼴. 시각처럼 세로로 줄이 맞아야 하는 글자에 쓴다.
pub fn digits(size: f64) -> Retained<NSFont> {
    NSFont::monospacedDigitSystemFontOfSize_weight(size, unsafe { NSFontWeightRegular })
}

pub fn text(s: &str, font: &NSFont, color: &NSColor) -> Text {
    let values: [&AnyObject; 2] = [font.as_ref(), color.as_ref()];
    let attrs = NSDictionary::from_slices(
        &[unsafe { NSFontAttributeName }, unsafe { NSForegroundColorAttributeName }],
        &values,
    );
    unsafe {
        NSMutableAttributedString::initWithString_attributes(
            NSMutableAttributedString::alloc(),
            &NSString::from_str(s),
            Some(&attrs),
        )
    }
}

pub fn width(a: &NSMutableAttributedString) -> f64 {
    a.size().width.ceil()
}

/// 한 줄로 그린다. 넘치면 `mode`대로 줄인다. `mid_y`는 줄의 세로 가운데다.
pub fn line(
    a: &NSMutableAttributedString,
    x: f64,
    mid_y: f64,
    width: f64,
    mode: NSLineBreakMode,
    align: NSTextAlignment,
) {
    if width <= 0.0 {
        return;
    }
    let para = NSMutableParagraphStyle::new();
    para.setLineBreakMode(mode);
    para.setAlignment(align);
    let all = NSRange::new(0, a.length());
    unsafe { a.addAttribute_value_range(NSParagraphStyleAttributeName, AsRef::<AnyObject>::as_ref(&*para), all) };
    let h = a.size().height.ceil();
    a.drawInRect(NSRect::new(NSPoint::new(x, (mid_y - h / 2.0).round()), NSSize::new(width, h)));
}

/// 줄이지 않고 왼쪽 끝 `x`에서 그린다. 그린 너비를 돌려준다.
pub fn at(a: &NSMutableAttributedString, x: f64, mid_y: f64) -> f64 {
    let w = width(a);
    line(a, x, mid_y, w + 1.0, NSLineBreakMode::ByClipping, NSTextAlignment::Left);
    w
}

pub fn rounded(rect: NSRect, radius: f64) -> Retained<NSBezierPath> {
    NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(rect, radius, radius)
}

pub fn fill(path: &NSBezierPath, color: &NSColor) {
    color.setFill();
    path.fill();
}

pub fn hairline(x0: f64, x1: f64, y: f64, color: &NSColor) {
    fill(&NSBezierPath::bezierPathWithRect(NSRect::new(NSPoint::new(x0, y), NSSize::new(x1 - x0, 1.0))), color);
}

/// 본문 색을 옅게 깐 색. 강조한 행, 키 모양, 알약 모양의 바탕에 쓴다.
pub fn wash(alpha: f64) -> Retained<NSColor> {
    NSColor::labelColor().colorWithAlphaComponent(alpha)
}

const KEY_H: f64 = 18.0;

fn key_glyph(label: &str) -> Text {
    text(label, &medium(10.5), &NSColor::secondaryLabelColor())
}

pub fn keycap_width(label: &str) -> f64 {
    (width(&key_glyph(label)) + 10.0).max(KEY_H + 2.0)
}

/// 키 모양. 왼쪽 끝 `x`와 세로 가운데 `mid_y`에 그리고 너비를 돌려준다.
pub fn keycap(label: &str, x: f64, mid_y: f64) -> f64 {
    let w = keycap_width(label);
    let rect = NSRect::new(NSPoint::new(x, mid_y - KEY_H / 2.0), NSSize::new(w, KEY_H));
    fill(&rounded(rect, 5.0), &wash(0.09));
    line(&key_glyph(label), x, mid_y, w, NSLineBreakMode::ByClipping, NSTextAlignment::Center);
    w
}

/// 알약 모양 안에 글자 조각을 이어 그린다. 오른쪽 끝을 `right`에 맞추고 왼쪽 끝의 x를 돌려준다.
pub fn pill(parts: &[&NSMutableAttributedString], right: f64, mid_y: f64, color: &NSColor) -> f64 {
    const H: f64 = 22.0;
    const INSET: f64 = 9.0;
    let inner: f64 = parts.iter().map(|p| width(p)).sum();
    let left = right - inner - INSET * 2.0;
    let rect = NSRect::new(NSPoint::new(left, mid_y - H / 2.0), NSSize::new(right - left, H));
    fill(&rounded(rect, H / 2.0), color);
    let mut x = left + INSET;
    for p in parts {
        x += at(p, x, mid_y);
    }
    left
}

/// 글자 단위 구간(시작, 길이)의 글꼴을 바꾼다. 검색어와 일치한 글자를 굵게 할 때 쓴다.
pub fn emphasize(a: &NSMutableAttributedString, source: &str, chars: (usize, usize), font: &NSFont) {
    let utf16 = |n: usize| source.chars().take(n).map(char::len_utf16).sum::<usize>();
    let start = utf16(chars.0);
    let range = NSRange::new(start, utf16(chars.0 + chars.1) - start);
    unsafe { a.addAttribute_value_range(NSFontAttributeName, AsRef::<AnyObject>::as_ref(font), range) };
}

pub fn stroke(path: &NSBezierPath, color: &NSColor) {
    color.setStroke();
    path.setLineWidth(1.0);
    path.stroke();
}
