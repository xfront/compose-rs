//! 对齐 `ui-geometry` 与 `ui-graphics` 的几何模型。
//!
//! `Offset` / `Size` / `CornerRadius` / `RoundRect` / `Outline` / `Shape` 已由
//! `rustmp-foundation` 实现，这里统一重导出并补齐 `Rect` / `MutableRect`。

pub use rustmp_foundation::{
    CornerRadius, Offset, Outline, RoundRect, Shape, Size,
};

/// 对齐 Compose `Rect`（left/top/right/bottom，右/下为开边界）。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    pub left: f32,
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
}

impl Rect {
    pub const ZERO: Self = Self { left: 0.0, top: 0.0, right: 0.0, bottom: 0.0 };

    pub fn new(left: f32, top: f32, right: f32, bottom: f32) -> Self {
        Self { left, top, right, bottom }
    }

    pub fn fromOffsetSize(offset: Offset, size: Size) -> Self {
        Self::new(offset.x, offset.y, offset.x + size.width, offset.y + size.height)
    }

    pub fn zero() -> Self {
        Self::ZERO
    }

    /// Compose 不做非负裁剪，反向边界会得到负宽/高。
    pub fn width(self) -> f32 {
        self.right - self.left
    }

    pub fn height(self) -> f32 {
        self.bottom - self.top
    }

    pub fn size(self) -> Size {
        Size::new(self.width(), self.height())
    }

    pub fn isEmpty(self) -> bool {
        self.left >= self.right || self.top >= self.bottom
    }

    pub fn isFinite(self) -> bool {
        [self.left, self.top, self.right, self.bottom]
            .iter()
            .all(|value| (value.to_bits() & 0x7fff_ffff) < 0x7f80_0000)
    }

    pub fn center(self) -> Offset {
        Offset::new(self.left + self.width() / 2.0, self.top + self.height() / 2.0)
    }

    pub fn contains(self, point: Offset) -> bool {
        point.x >= self.left && point.x < self.right && point.y >= self.top && point.y < self.bottom
    }

    pub fn overlaps(self, other: Self) -> bool {
        self.left < other.right && other.left < self.right && self.top < other.bottom && other.top < self.bottom
    }

    /// 保留旧调用点的兼容别名；语义与 Compose `overlaps` 一致。
    pub fn intersects(self, other: Self) -> bool {
        self.overlaps(other)
    }

    /// 对齐 `Rect.intersect`：不相交时返回负宽/高的矩形。
    pub fn intersect(self, other: Self) -> Self {
        Self::new(
            self.left.max(other.left),
            self.top.max(other.top),
            self.right.min(other.right),
            self.bottom.min(other.bottom),
        )
    }

    /// 保留旧调用点的兼容别名。
    pub fn intersection(self, other: Self) -> Option<Self> {
        let rect = self.intersect(other);
        if rect.isEmpty() {
            None
        } else {
            Some(rect)
        }
    }

    pub fn translate(self, offset: Offset) -> Self {
        self.translateXY(offset.x, offset.y)
    }

    pub fn translateXY(self, translateX: f32, translateY: f32) -> Self {
        Self::new(
            self.left + translateX,
            self.top + translateY,
            self.right + translateX,
            self.bottom + translateY,
        )
    }

    pub fn inflate(self, delta: f32) -> Self {
        Self::new(self.left - delta, self.top - delta, self.right + delta, self.bottom + delta)
    }

    pub fn inflateBy(self, horizontal: f32, vertical: f32) -> Self {
        Self::new(
            self.left - horizontal,
            self.top - vertical,
            self.right + horizontal,
            self.bottom + vertical,
        )
    }

    pub fn deflate(self, delta: f32) -> Self {
        self.inflate(-delta)
    }

    pub fn toRoundRect(self, radius: CornerRadius) -> RoundRect {
        RoundRect::new(self.left, self.top, self.right, self.bottom, radius)
    }
}

/// 对齐 Compose `MutableRect`：可变矩形包装。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MutableRect(Rect);

impl MutableRect {
    pub fn new(left: f32, top: f32, right: f32, bottom: f32) -> Self {
        Self(Rect::new(left, top, right, bottom))
    }

    pub fn fromRect(rect: Rect) -> Self {
        Self(rect)
    }

    pub fn asRect(self) -> Rect {
        self.0
    }

    pub fn setLeft(&mut self, value: f32) {
        self.0.left = value;
    }

    pub fn setTop(&mut self, value: f32) {
        self.0.top = value;
    }

    pub fn setRight(&mut self, value: f32) {
        self.0.right = value;
    }

    pub fn setBottom(&mut self, value: f32) {
        self.0.bottom = value;
    }

    pub fn translate(&mut self, offset: Offset) {
        self.0 = self.0.translate(offset);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rect_geometry_follows_half_open_bounds() {
        let rect = Rect::fromOffsetSize(Offset::new(2.0, 3.0), Size::new(10.0, 20.0));
        assert_eq!(rect.center(), Offset::new(7.0, 13.0));
        assert!(rect.contains(Offset::new(2.0, 3.0)));
        assert!(!rect.contains(Offset::new(12.0, 23.0)));
        assert_eq!(rect.intersection(rect.translate(Offset::new(5.0, 5.0))), Some(Rect::new(7.0, 8.0, 12.0, 23.0)));
    }

    #[test]
    fn mutable_rect_setters_update_bounds() {
        let mut rect = MutableRect::new(0.0, 0.0, 10.0, 10.0);
        rect.setRight(20.0);
        rect.setBottom(30.0);
        rect.translate(Offset::new(1.0, 2.0));
        assert_eq!(rect.asRect(), Rect::new(1.0, 2.0, 21.0, 32.0));
    }
}
