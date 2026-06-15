//! 对齐 `androidx.compose.ui.semantics` 的 key/receiver/modifier 数据模型。
//!
//! SemanticsOwner/Node 树与平台无障碍桥接依赖宿主，当前只实现可组合的
//! 配置树与属性读写；渲染层可通过 `currentSemantics()` 读取配置。

use rustmp_runtime::prelude::*;
use std::marker::PhantomData;

/// 对齐 `SemanticsPropertyKey<T>`。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SemanticsPropertyKey<T> {
    pub name: &'static str,
    pub mergePolicy: SemanticsMergePolicy,
    marker: PhantomData<T>,
}

impl<T> SemanticsPropertyKey<T> {
    pub fn new(name: &'static str, mergePolicy: SemanticsMergePolicy) -> Self {
        Self { name, mergePolicy, marker: PhantomData }
    }
}

/// 对齐 `SemanticsMergePolicy` 的常用策略。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SemanticsMergePolicy {
    KeepDefined,
    MergeIfCompatible,
    Hide,
}

pub fn contentDescriptionKey() -> SemanticsPropertyKey<String> {
    SemanticsPropertyKey::new("ContentDescription", SemanticsMergePolicy::MergeIfCompatible)
}

pub fn testTagKey() -> SemanticsPropertyKey<String> {
    SemanticsPropertyKey::new("TestTag", SemanticsMergePolicy::KeepDefined)
}

/// 已写入的语义属性。
#[derive(Clone, Debug, PartialEq)]
pub struct SemanticsProperty {
    pub name: &'static str,
    pub value: String,
    pub mergePolicy: SemanticsMergePolicy,
}

/// 可变的语义配置，对齐 `SemanticsPropertyReceiver`。
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SemanticsConfig {
    properties: Vec<SemanticsProperty>,
}

impl SemanticsConfig {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn set<T: ToString>(&mut self, key: SemanticsPropertyKey<T>, value: T) {
        self.properties.retain(|property| property.name != key.name);
        self.properties.push(SemanticsProperty {
            name: key.name,
            value: value.to_string(),
            mergePolicy: key.mergePolicy,
        });
    }

    pub fn get(&self, name: &str) -> Option<&str> {
        self.properties
            .iter()
            .find(|property| property.name == name)
            .map(|property| property.value.as_str())
    }

    pub fn properties(&self) -> &[SemanticsProperty] {
        &self.properties
    }

    pub fn isEmpty(&self) -> bool {
        self.properties.is_empty()
    }

    /// 合并父配置：同 name 时子配置优先。
    pub fn merge(&self, parent: &SemanticsConfig) -> SemanticsConfig {
        let mut merged = parent.clone();
        for property in &self.properties {
            merged.properties.retain(|existing| existing.name != property.name);
            merged.properties.push(property.clone());
        }
        merged
    }
}

/// 对齐 `SemanticsPropertyReceiver`。
pub trait SemanticsPropertyReceiver {
    fn setSemantics<T: ToString>(&mut self, key: SemanticsPropertyKey<T>, value: T);
}

impl SemanticsPropertyReceiver for SemanticsConfig {
    fn setSemantics<T: ToString>(&mut self, key: SemanticsPropertyKey<T>, value: T) {
        self.set(key, value);
    }
}

#[derive(Clone, Copy)]
struct SemanticsLocals {
    config: CompositionLocal<SemanticsConfig>,
}

impl Default for SemanticsLocals {
    fn default() -> Self {
        Self { config: compositionLocalOf(SemanticsConfig::new()) }
    }
}

fn locals() -> SemanticsLocals {
    *extension::<SemanticsLocals>().borrow()
}

pub fn localSemantics() -> CompositionLocal<SemanticsConfig> {
    locals().config
}

pub fn currentSemantics() -> SemanticsConfig {
    currentLocal(localSemantics())
}

/// 对齐 `Modifier.semantics(mergeDescendants, properties)`：提供子树语义配置。
#[allow(non_snake_case)]
#[composable]
pub fn Semantics(
    mergeDescendants: bool,
    config: SemanticsConfig,
    content: impl FnOnce(),
) {
    let resolved = if mergeDescendants {
        config.merge(&currentSemantics())
    } else {
        config
    };
    CompositionLocalProvider(localSemantics(), resolved, content);
}

#[cfg(test)]
mod tests {
    use super::*;
    use rustmp_runtime::runtime::ComposeContext;

    #[test]
    fn semantics_config_sets_and_merges_properties() {
        let mut child = SemanticsConfig::new();
        child.set(testTagKey(), "button".to_string());
        let mut parent = SemanticsConfig::new();
        parent.set(contentDescriptionKey(), "Submit".to_string());
        parent.set(testTagKey(), "parent".to_string());
        let merged = child.merge(&parent);
        assert_eq!(merged.get("TestTag"), Some("button"));
        assert_eq!(merged.get("ContentDescription"), Some("Submit"));
    }

    #[test]
    fn semantics_composable_provides_config_to_children() {
        let context = ComposeContext::new();
        let window = context.createWindow();
        let mut config = SemanticsConfig::new();
        config.set(testTagKey(), "root".to_string());
        context.recompose(window, |_| {
            rustmp_call!(Semantics, false, config.clone(), || {
                assert_eq!(currentSemantics().get("TestTag"), Some("root"));
            });
        });
    }
}
