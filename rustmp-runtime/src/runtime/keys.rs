//! 对齐 `androidx.compose.runtime.key(...)`：用显式 key 派生 group 身份。
//!
//! Kotlin 的 key 是编译器生成 group key 的 API；这里把父调用点与显式 key 混合成
//! 稳定的 u64，作为 restart group 的 key，使循环/列表项在顺序变化时保留各自状态。

/// 把父调用点与显式 key 混合成稳定的 group key。
pub fn keyedSite(parent_site: u64, key: u64) -> u64 {
    let mut value = parent_site ^ key ^ 0x9e37_79b9_7f4a_7c15;
    value ^= value >> 33;
    value = value.wrapping_mul(0xff51_afd7_ed55_8ccd);
    value ^= value >> 33;
    value = value.wrapping_mul(0xc4ce_b9fe_1a85_ec53);
    value ^ value >> 33
}

/// 显式 key 包裹的 content：同 key 复用 group，key 变化时拥有独立身份。
#[allow(non_snake_case)]
#[crate::composable]
pub fn Key(key: u64, content: impl FnOnce()) {
    let site = keyedSite(composer.callSite(), key);
    let child = composer.child(site, composer.sourceInfo(), composer.changed());
    let restart = composer.startRestartGroup(site, composer.changed());
    if crate::runtime::restartGroupShouldExecute(&restart) {
        crate::runtime::withComposer(child, content);
    }
    composer.endRestartGroup();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keyed_site_is_stable_and_distinct() {
        assert_eq!(keyedSite(100, 7), keyedSite(100, 7));
        assert_ne!(keyedSite(100, 7), keyedSite(100, 8));
        assert_ne!(keyedSite(100, 7), keyedSite(101, 7));
    }
}
