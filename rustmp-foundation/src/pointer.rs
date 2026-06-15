//! 通用指针路由层：命中测试 + 左键拖拽状态机 + 悬停追踪 + 右键上下文。
//!
//! rustmp 的控件没有自带手势系统；交互统一由宿主把原始指针事件转发进
//! [`PointerRouter`]，路由层负责：
//! * 命中测试：z 序优先，同层按注册顺序后者优先（后组合者在上）；
//! * 左键拖拽状态机：按下 → 位移超过 [`POINTER_DRAG_SLOP`] 进入拖拽 →
//!   抬起产出 `DragEnd`，Esc 或 `cancelAll` 产出 `DragCancel`。拖拽区域在
//!   进入拖拽时锁定，指针移出区域仍继续拖拽（拖出布局浮起依赖此语义）；
//! * 单击识别：按下与抬起落在同一区域且未进入拖拽；
//! * 右键：按下时命中即产出 `ContextClick`；
//! * 悬停：非拖拽期间进入/离开区域产出 `HoverEnter` / `HoverExit`，
//!   进入拖拽时悬停冻结并先退出当前悬停。
//!
//! 每轮布局由渲染层调用 [`PointerRouter::setRegions`] 重建区域表（几何单一
//! 真源在渲染侧），宿主转发事件后消费返回的 `Vec<PointerEvent>` 按 region
//! id 分发语义。路由器是纯状态机，不依赖运行时。

/// 命中矩形 `(x, y, w, h)`，窗口绝对像素坐标。
pub type PointerRect = (f32, f32, f32, f32);

/// 按下到进入拖拽的位移阈值（px）。
pub const POINTER_DRAG_SLOP: f32 = 8.0;

/// 一个可命中的区域。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PointerRegion {
    /// 区域 id（消费方自行编码语义，如「标签头 3 的关闭钮」）。
    pub id: u64,
    /// 命中矩形。
    pub rect: PointerRect,
    /// z 序：数值大者优先命中；同层按注册顺序后者优先。
    pub z: u32,
    /// 禁用的区域不参与命中（但保留在表里便于整表重建）。
    pub enabled: bool,
}

impl PointerRegion {
    pub fn new(id: u64, rect: PointerRect) -> Self {
        Self { id, rect, z: 0, enabled: true }
    }

    /// 设置 z 序（数值大者优先）。
    pub fn withZ(mut self, z: u32) -> Self {
        self.z = z;
        self
    }

    /// 设置启用状态。
    pub fn withEnabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    /// 点是否落在矩形内（右/下边界开区间）。
    pub fn contains(&self, x: f32, y: f32) -> bool {
        let (rx, ry, rw, rh) = self.rect;
        x >= rx && x < rx + rw && y >= ry && y < ry + rh
    }
}

/// 触发事件的鼠标按键。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PointerButton {
    Left,
    Right,
}

/// 路由层产出的语义事件；消费方按 `region` id 分发。
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PointerEvent {
    /// 单击（按下与抬起落在同一区域且未进入拖拽）。
    Click { region: u64, x: f32, y: f32 },
    /// 右键点击。
    ContextClick { region: u64, x: f32, y: f32 },
    /// 进入拖拽（位移超过阈值的第一帧；同帧紧跟一条 `DragMove`）。
    DragStart { region: u64, x: f32, y: f32 },
    /// 拖拽移动（每帧）。
    DragMove { region: u64, x: f32, y: f32 },
    /// 拖拽结束（抬起）。
    DragEnd { region: u64, x: f32, y: f32 },
    /// 拖拽被取消（Esc / `cancelAll`）。
    DragCancel { region: u64 },
    /// 悬停进入。
    HoverEnter { region: u64 },
    /// 悬停离开。
    HoverExit { region: u64 },
}

/// 进行中的按住状态（私有）。
#[derive(Clone, Copy, Debug)]
struct PointerPress {
    /// 按下时命中的区域（拖拽期间锁定）。
    region: u64,
    /// 按下点。
    press_x: f32,
    press_y: f32,
    /// 是否已进入拖拽（超过阈值）。
    dragging: bool,
}

/// 指针路由器：持有区域表与按住/悬停状态，把原始指针事件翻译成语义事件。
#[derive(Clone, Debug)]
pub struct PointerRouter {
    regions: Vec<PointerRegion>,
    press: Option<PointerPress>,
    hover: Option<u64>,
    drag_slop: f32,
}

impl Default for PointerRouter {
    fn default() -> Self {
        Self { regions: Vec::new(), press: None, hover: None, drag_slop: POINTER_DRAG_SLOP }
    }
}

impl PointerRouter {
    pub fn new() -> Self {
        Self::default()
    }

    /// 重建区域表（每轮布局后由渲染层调用；区域按渲染顺序排列）。
    pub fn setRegions(&mut self, regions: Vec<PointerRegion>) {
        self.regions = regions;
    }

    /// 当前区域表。
    pub fn regions(&self) -> &[PointerRegion] {
        &self.regions
    }

    /// 覆盖拖拽阈值（默认 [`POINTER_DRAG_SLOP`]；测试可调小）。
    pub fn setDragSlop(&mut self, slop: f32) {
        self.drag_slop = slop;
    }

    /// 命中测试：z 序最大者优先，同层后注册优先；禁用区域跳过。
    pub fn hitTest(&self, x: f32, y: f32) -> Option<u64> {
        let mut best: Option<(u32, usize)> = None;
        for (i, r) in self.regions.iter().enumerate() {
            if !r.enabled || !r.contains(x, y) {
                continue;
            }
            let better = match best {
                None => true,
                Some((bz, _)) => r.z >= bz,
            };
            if better {
                best = Some((r.z, i));
            }
        }
        best.map(|(_, i)| self.regions[i].id)
    }

    /// 按下。左键记录按住状态（不立即产出事件）；右键命中即产出
    /// `ContextClick`，未命中产出空。
    pub fn pointerDown(&mut self, button: PointerButton, x: f32, y: f32) -> Vec<PointerEvent> {
        match button {
            PointerButton::Right => match self.hitTest(x, y) {
                Some(region) => vec![PointerEvent::ContextClick { region, x, y }],
                None => Vec::new(),
            },
            PointerButton::Left => {
                if let Some(region) = self.hitTest(x, y) {
                    self.press =
                        Some(PointerPress { region, press_x: x, press_y: y, dragging: false });
                }
                Vec::new()
            }
        }
    }

    /// 移动：更新悬停；按住中位移超过阈值则进入拖拽并锁定区域。
    pub fn pointerMove(&mut self, x: f32, y: f32) -> Vec<PointerEvent> {
        let mut out = Vec::new();
        if let Some(press) = self.press {
            if press.dragging {
                out.push(PointerEvent::DragMove { region: press.region, x, y });
                return out;
            }
            let dx = x - press.press_x;
            let dy = y - press.press_y;
            if dx.hypot(dy) >= self.drag_slop {
                let region = press.region;
                self.press = Some(PointerPress { dragging: true, ..press });
                // 进入拖拽：悬停冻结并退出当前悬停。
                if let Some(h) = self.hover.take() {
                    out.push(PointerEvent::HoverExit { region: h });
                }
                out.push(PointerEvent::DragStart { region, x, y });
                out.push(PointerEvent::DragMove { region, x, y });
                return out;
            }
            // 未超过阈值的按住移动不产出事件。
            return out;
        }
        // 悬停更新。
        let hit = self.hitTest(x, y);
        match (self.hover, hit) {
            (Some(h), Some(n)) if h == n => {}
            (Some(h), other) => {
                out.push(PointerEvent::HoverExit { region: h });
                self.hover = other;
                if let Some(n) = other {
                    out.push(PointerEvent::HoverEnter { region: n });
                }
            }
            (None, Some(n)) => {
                self.hover = Some(n);
                out.push(PointerEvent::HoverEnter { region: n });
            }
            (None, None) => {}
        }
        out
    }

    /// 抬起。左键：拖拽中产出 `DragEnd`；未进入拖拽且仍在原区域产出
    /// `Click`；移出原区域则视为取消（不产出）。右键抬起不产出事件。
    pub fn pointerUp(&mut self, button: PointerButton, x: f32, y: f32) -> Vec<PointerEvent> {
        match button {
            PointerButton::Right => Vec::new(),
            PointerButton::Left => {
                let Some(press) = self.press.take() else {
                    return Vec::new();
                };
                let region = press.region;
                if press.dragging {
                    vec![PointerEvent::DragEnd { region, x, y }]
                } else if self.hitTest(x, y) == Some(region) {
                    vec![PointerEvent::Click { region, x, y }]
                } else {
                    Vec::new()
                }
            }
        }
    }

    /// Esc 键：取消进行中的拖拽（未进入拖拽的按住仅复位）。
    pub fn keyEscape(&mut self) -> Vec<PointerEvent> {
        let Some(press) = self.press.take() else {
            return Vec::new();
        };
        if press.dragging {
            vec![PointerEvent::DragCancel { region: press.region }]
        } else {
            Vec::new()
        }
    }

    /// 强制复位（窗口失焦 / 状态重置）：进行中的拖拽产出 `DragCancel`。
    pub fn cancelAll(&mut self) -> Vec<PointerEvent> {
        let Some(press) = self.press.take() else {
            return Vec::new();
        };
        if press.dragging {
            vec![PointerEvent::DragCancel { region: press.region }]
        } else {
            Vec::new()
        }
    }

    /// 是否有进行中的拖拽（供宿主查询光标形态等）。
    pub fn isDragging(&self) -> bool {
        self.press.map(|p| p.dragging).unwrap_or(false)
    }

    /// 当前悬停的区域 id。
    pub fn hovered(&self) -> Option<u64> {
        self.hover
    }
}
