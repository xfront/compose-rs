//! 对齐 `androidx.compose.ui.Modifier` 与 `Modifier.Node` 的同步近似。
//!
//! foundation 已有链式 `Modifier`；这里在其上加入 Draw/Semantics/PointerInput/Focus
//! 节点，实现 attach/detach 生命周期与按 kind 查询，避免依赖 Owner/CoroutineScope。

use rustmp_runtime::prelude::*;

use crate::focus::FocusProperties;
use crate::pointer::PointerInputConfig;
use crate::semantics::SemanticsConfig;

pub use rustmp_foundation::{
    background, border, fillMaxSize, measurePadding, padding, paddingAll, resolveModifier, size,
    Constraints, Modifier as FoundationModifier, ModifierElement, PaddingValues, PaddedMeasureResult,
    ResolvedModifier, ShapeSpec,
};

/// 对齐 `Modifier.Node` 的类别。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ModifierNodeKind {
    Layout,
    Draw,
    Semantics,
    PointerInput,
    Focus,
    Custom,
}

/// 对齐 `Modifier.Element`。
pub trait ModifierElementLike {
    fn kind(&self) -> ModifierNodeKind;
    fn name(&self) -> &'static str;
}

/// DrawModifierNode 的纯数据配置。
#[derive(Clone, Debug, PartialEq)]
pub struct DrawNodeSpec {
    pub commands: Vec<DrawCmd>,
}

/// UI 层的 Modifier 元素；foundation 元素被包装为 Layout 节点。
#[derive(Clone, Debug, PartialEq)]
pub enum UiModifierElement {
    Foundation(ModifierElement),
    Draw(DrawNodeSpec),
    Semantics(SemanticsConfig),
    PointerInput(PointerInputConfig),
    Focus(FocusProperties),
    Custom(&'static str),
}

impl ModifierElementLike for UiModifierElement {
    fn kind(&self) -> ModifierNodeKind {
        match self {
            Self::Foundation(_) => ModifierNodeKind::Layout,
            Self::Draw(_) => ModifierNodeKind::Draw,
            Self::Semantics(_) => ModifierNodeKind::Semantics,
            Self::PointerInput(_) => ModifierNodeKind::PointerInput,
            Self::Focus(_) => ModifierNodeKind::Focus,
            Self::Custom(_) => ModifierNodeKind::Custom,
        }
    }

    fn name(&self) -> &'static str {
        match self {
            Self::Foundation(element) => match element {
                ModifierElement::Padding(_) => "Padding",
                ModifierElement::Size { .. } => "Size",
                ModifierElement::FillMaxSize(_) => "FillMaxSize",
                ModifierElement::Offset { .. } => "Offset",
                ModifierElement::Weight(_) => "Weight",
                ModifierElement::Align(_) => "Align",
                ModifierElement::Background { .. } => "Background",
                ModifierElement::Border { .. } => "Border",
            },
            Self::Draw(_) => "Draw",
            Self::Semantics(_) => "Semantics",
            Self::PointerInput(_) => "PointerInput",
            Self::Focus(_) => "Focus",
            Self::Custom(name) => name,
        }
    }
}

/// UI 层 Modifier 链，保留 foundation 的 fold/any/all 语义。
#[derive(Clone, Debug, Default, PartialEq)]
pub struct UiModifier {
    elements: Vec<UiModifierElement>,
}

impl UiModifier {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn then(mut self, other: Self) -> Self {
        self.elements.extend(other.elements);
        self
    }

    pub fn isEmpty(&self) -> bool {
        self.elements.is_empty()
    }

    pub fn elements(&self) -> &[UiModifierElement] {
        &self.elements
    }

    pub fn foldIn<R>(&self, initial: R, operation: impl Fn(R, &UiModifierElement) -> R) -> R {
        self.elements.iter().fold(initial, operation)
    }

    pub fn foldOut<R>(&self, initial: R, operation: impl Fn(&UiModifierElement, R) -> R) -> R {
        self.elements.iter().rev().fold(initial, |acc, element| operation(element, acc))
    }

    pub fn any(&self, predicate: impl Fn(&UiModifierElement) -> bool) -> bool {
        self.elements.iter().any(predicate)
    }

    pub fn all(&self, predicate: impl Fn(&UiModifierElement) -> bool) -> bool {
        self.elements.iter().all(predicate)
    }

    pub fn nodeKinds(&self) -> Vec<ModifierNodeKind> {
        self.elements.iter().map(|element| element.kind()).collect()
    }
}

impl From<rustmp_foundation::Modifier> for UiModifier {
    fn from(modifier: rustmp_foundation::Modifier) -> Self {
        Self {
            elements: modifier
                .elements()
                .iter()
                .cloned()
                .map(UiModifierElement::Foundation)
                .collect(),
        }
    }
}

pub fn drawModifier(command: DrawCmd) -> UiModifier {
    UiModifier {
        elements: vec![UiModifierElement::Draw(DrawNodeSpec { commands: vec![command] })],
    }
}

pub fn semanticsModifier(config: SemanticsConfig) -> UiModifier {
    UiModifier {
        elements: vec![UiModifierElement::Semantics(config)],
    }
}

pub fn pointerInputModifier(config: PointerInputConfig) -> UiModifier {
    UiModifier {
        elements: vec![UiModifierElement::PointerInput(config)],
    }
}

pub fn focusModifier(properties: FocusProperties) -> UiModifier {
    UiModifier {
        elements: vec![UiModifierElement::Focus(properties)],
    }
}

/// 对齐 `Modifier.Node`：由 attach/detach 控制生命周期。
#[derive(Clone, Debug, PartialEq)]
pub struct ModifierNode {
    pub id: u64,
    pub kind: ModifierNodeKind,
    pub name: &'static str,
    pub attached: bool,
}

/// 同步版 ModifierNodeChain：不持有 coroutineScope。
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ModifierNodeChain {
    nodes: Vec<ModifierNode>,
    specs: Vec<UiModifierElement>,
    nextId: u64,
}

impl ModifierNodeChain {
    pub fn new() -> Self {
        Self::default()
    }

    /// 对齐 Modifier.Node 的 onAttach。
    pub fn attach(&mut self, modifier: &UiModifier) {
        self.detach();
        for element in modifier.elements() {
            let id = self.nextId;
            self.nextId = self.nextId.wrapping_add(1);
            self.nodes.push(ModifierNode {
                id,
                kind: element.kind(),
                name: element.name(),
                attached: true,
            });
            self.specs.push(element.clone());
        }
    }

    /// 对齐 Modifier.Node 的 onDetach。
    pub fn detach(&mut self) {
        for node in &mut self.nodes {
            node.attached = false;
        }
        self.nodes.clear();
        self.specs.clear();
    }

    pub fn nodes(&self) -> &[ModifierNode] {
        &self.nodes
    }

    pub fn attachedCount(&self) -> usize {
        self.nodes.iter().filter(|node| node.attached).count()
    }

    pub fn countOf(&self, kind: ModifierNodeKind) -> usize {
        self.nodes
            .iter()
            .filter(|node| node.attached && node.kind == kind)
            .count()
    }

    /// 按 attach 顺序收集 Draw 节点产出的绘制命令。
    pub fn drawCommands(&self) -> Vec<DrawCmd> {
        let mut commands = Vec::new();
        for (node, spec) in self.nodes.iter().zip(self.specs.iter()) {
            if node.attached {
                if let UiModifierElement::Draw(draw) = spec {
                    commands.extend(draw.commands.iter().cloned());
                }
            }
        }
        commands
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pointer::PointerEventPass;
    use rustmp_foundation::{paddingAll, Modifier};

    #[test]
    fn ui_modifier_preserves_foundation_and_fold_semantics() {
        let foundation: rustmp_foundation::Modifier = paddingAll(4.0);
        let modifier = UiModifier::from(foundation)
            .then(drawModifier(DrawCmd::Rect {
                x: 0.0, y: 0.0, width: 1.0, height: 1.0, color: [1.0; 4],
            }));
        assert_eq!(modifier.nodeKinds(), vec![ModifierNodeKind::Layout, ModifierNodeKind::Draw]);
        let names = modifier.foldIn(Vec::new(), |mut names, element| {
            names.push(element.name());
            names
        });
        assert_eq!(names, vec!["Padding", "Draw"]);
        assert!(modifier.any(|element| element.kind() == ModifierNodeKind::Draw));
        assert!(modifier.all(|element| !matches!(element, UiModifierElement::Custom(_))));
    }

    #[test]
    fn node_chain_attaches_and_detaches_nodes() {
        let modifier = drawModifier(DrawCmd::Rect {
            x: 1.0, y: 2.0, width: 3.0, height: 4.0, color: [0.0, 0.0, 0.0, 1.0],
        })
        .then(semanticsModifier(SemanticsConfig::new()))
        .then(pointerInputModifier(PointerInputConfig {
            key: 1,
            pass: PointerEventPass::Main,
        }))
        .then(focusModifier(FocusProperties::default()));

        let mut chain = ModifierNodeChain::new();
        chain.attach(&modifier);
        assert_eq!(chain.attachedCount(), 4);
        assert_eq!(chain.countOf(ModifierNodeKind::Draw), 1);
        assert_eq!(chain.drawCommands().len(), 1);

        chain.detach();
        assert_eq!(chain.attachedCount(), 0);
        assert!(chain.drawCommands().is_empty());
    }

    #[test]
    fn empty_foundation_modifier_has_no_nodes() {
        let modifier = UiModifier::from(Modifier::new());
        assert!(modifier.isEmpty());
    }
}
