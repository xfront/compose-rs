//! 图表比例尺与刻度计算：对齐 compose-rs `widgets/chart.rs` 的 `plot` 基元。
//!
//! 纯计算、不依赖组合上下文，可直接单测。

use rustmp_runtime::prelude::Color;

/// 线性比例尺：值域 → 像素域。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ScaleLinear {
    domainStart: f32,
    domainDiff: f32,
    rangeStart: f32,
    rangeDiff: f32,
}

impl ScaleLinear {
    /// `domain` = [最小值, 最大值]；`range` = [起点, 终点]（像素）。
    pub fn new(domain: [f32; 2], range: [f32; 2]) -> Self {
        let diff = domain[1] - domain[0];
        Self {
            domainStart: domain[0],
            domainDiff: if diff.abs() < 1e-6 { 1.0 } else { diff },
            rangeStart: range[0],
            rangeDiff: range[1] - range[0],
        }
    }

    /// 值 → 像素位置。
    pub fn positionOf(&self, value: f32) -> f32 {
        self.rangeStart + (value - self.domainStart) / self.domainDiff * self.rangeDiff
    }

    /// 像素位置 → 值。
    pub fn valueAt(&self, position: f32) -> f32 {
        if self.rangeDiff.abs() < 1e-6 {
            return self.domainStart;
        }
        self.domainStart + (position - self.rangeStart) / self.rangeDiff * self.domainDiff
    }

    /// 等分刻度值。
    pub fn ticks(&self, count: usize) -> Vec<f32> {
        linearTicks(
            self.domainStart,
            self.domainStart + self.domainDiff,
            count,
        )
    }
}

/// 频带比例尺（类目轴）：每个类目占一段频带。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ScaleBand {
    rangeStart: f32,
    rangeDiff: f32,
    count: usize,
    paddingInner: f32,
    paddingOuter: f32,
    maxBandWidth: Option<f32>,
}

impl ScaleBand {
    /// `count` 个类目均匀分布在 `range` 内。
    pub fn new(count: usize, range: [f32; 2]) -> Self {
        Self {
            rangeStart: range[0],
            rangeDiff: range[1] - range[0],
            count,
            paddingInner: 0.1,
            paddingOuter: 0.1,
            maxBandWidth: None,
        }
    }

    /// 类目之间留白比例（0~0.95）。
    pub fn paddingInner(mut self, padding: f32) -> Self {
        self.paddingInner = padding.clamp(0.0, 0.95);
        self
    }

    /// 两端留白比例（0~0.95）。
    pub fn paddingOuter(mut self, padding: f32) -> Self {
        self.paddingOuter = padding.clamp(0.0, 0.95);
        self
    }

    /// 单段最大宽度。
    pub fn maxBandWidth(mut self, width: f32) -> Self {
        self.maxBandWidth = Some(width);
        self
    }

    /// 类目步距。
    pub fn step(&self) -> f32 {
        if self.count == 0 {
            return 0.0;
        }
        let step = self.rangeDiff
            / (self.count as f32 - self.paddingInner + 2.0 * self.paddingOuter).max(0.001);
        match self.maxBandWidth {
            Some(max) => step.min(max),
            None => step,
        }
    }

    /// 单段宽度。
    pub fn bandWidth(&self) -> f32 {
        (self.step() * (1.0 - self.paddingInner)).max(0.0)
    }

    /// 第 `index` 段起点。
    pub fn bandStart(&self, index: usize) -> f32 {
        self.rangeStart + self.paddingOuter * self.step() + index as f32 * self.step()
    }

    /// 第 `index` 段中心。
    pub fn bandCenter(&self, index: usize) -> f32 {
        self.bandStart(index) + self.bandWidth() * 0.5
    }

    /// 像素位置 → 类目下标（命中测试用，越界时钳制到首尾）。
    pub fn indexFor(&self, position: f32) -> usize {
        if self.count == 0 {
            return 0;
        }
        let step = self.step();
        if step <= 0.0 {
            return 0;
        }
        let raw = ((position - self.rangeStart - self.paddingOuter * step) / step).floor() as i64;
        raw.clamp(0, self.count as i64 - 1) as usize
    }
}

/// 点比例尺（等距类目，用于折线族）。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ScalePoint {
    rangeStart: f32,
    rangeDiff: f32,
    count: usize,
}

impl ScalePoint {
    /// `count` 个点均匀分布在 `range` 的首尾之间。
    pub fn new(count: usize, range: [f32; 2]) -> Self {
        Self {
            rangeStart: range[0],
            rangeDiff: range[1] - range[0],
            count,
        }
    }

    /// 第 `index` 个点的位置。
    pub fn positionOf(&self, index: usize) -> f32 {
        if self.count <= 1 {
            return self.rangeStart + self.rangeDiff * 0.5;
        }
        self.rangeStart + self.rangeDiff * (index as f32 / (self.count - 1) as f32)
    }

    /// 最近点下标（命中测试用）。
    pub fn nearestIndex(&self, position: f32) -> usize {
        if self.count == 0 {
            return 0;
        }
        if self.count == 1 || self.rangeDiff.abs() < 1e-6 {
            return 0;
        }
        let scaled = (position - self.rangeStart) / self.rangeDiff * (self.count - 1) as f32;
        (scaled.round().max(0.0) as usize).min(self.count - 1)
    }
}

/// 「漂亮」的刻度步长（1/2/5 × 10ⁿ）。
pub fn niceStep(rough: f32) -> f32 {
    if rough <= 0.0 || !rough.is_finite() {
        return 1.0;
    }
    let exponent = rough.log10().floor();
    let base = 10f32.powf(exponent);
    let factor = rough / base;
    let multiple = if factor <= 1.0 {
        1.0
    } else if factor <= 2.0 {
        2.0
    } else if factor <= 5.0 {
        5.0
    } else {
        10.0
    };
    multiple * base
}

/// 线性刻度值（min..max 均分 `count` 段）。
pub fn linearTicks(min: f32, max: f32, count: usize) -> Vec<f32> {
    let segments = count.max(1);
    (0..=segments)
        .map(|i| min + (max - min) * (i as f32 / segments as f32))
        .collect()
}

/// 取整后的「漂亮」值域 `(min, max)`。
pub fn niceLinearDomain(min: f32, max: f32, count: usize) -> (f32, f32) {
    if !min.is_finite() || !max.is_finite() {
        return (0.0, 1.0);
    }
    let (low, high) = if min > max { (max, min) } else { (min, max) };
    if (high - low).abs() < 1e-6 {
        return (low, low + 1.0);
    }
    let step = niceStep((high - low) / count.max(1) as f32);
    ((low / step).floor() * step, (high / step).ceil() * step)
}

/// 刻度文本（整数去小数；大数用 k 缩写）。
pub fn formatTick(value: f32) -> String {
    if !value.is_finite() {
        return "—".to_string();
    }
    if (value - value.round()).abs() < 1e-6 {
        format!("{}", value.round() as i64)
    } else if value.abs() >= 1000.0 {
        format!("{:.1}k", value / 1000.0)
    } else {
        format!("{:.1}", value)
    }
}

/// 稀疏标注的类目下标（等距抽稀）。
pub fn labeledItems(length: usize, labelCount: usize) -> Vec<usize> {
    if length == 0 {
        return Vec::new();
    }
    let want = labelCount.max(1).min(length);
    let mut result = Vec::with_capacity(want);
    for i in 0..want {
        result.push(i * (length - 1) / (want - 1).max(1));
    }
    result.dedup();
    result
}

/// Material 3 系列调色板（透明色代表自动取色）。
pub fn seriesPalette(index: usize) -> Color {
    fn channel(value: u8) -> f32 {
        value as f32 / 255.0
    }
    let palette: [Color; 8] = [
        [channel(0x67), channel(0x50), channel(0xA4), 1.0],
        [0.0, channel(0x63), channel(0x9B), 1.0],
        [channel(0x8F), channel(0x4C), channel(0x38), 1.0],
        [channel(0x3F), channel(0x68), channel(0x37), 1.0],
        [channel(0x7D), channel(0x52), channel(0x60), 1.0],
        [channel(0x62), channel(0x5B), channel(0x71), 1.0],
        [channel(0xB5), channel(0x83), channel(0x10), 1.0],
        [0.0, channel(0x6A), channel(0x6A), 1.0],
    ];
    palette[index % palette.len()]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scale_linear_maps_both_directions() {
        let scale = ScaleLinear::new([0.0, 10.0], [100.0, 0.0]);
        assert!((scale.positionOf(2.5) - 75.0).abs() < 1e-6);
        assert!((scale.valueAt(75.0) - 2.5).abs() < 1e-6);
    }

    #[test]
    fn scale_band_and_point_hit_testing() {
        let band = ScaleBand::new(4, [0.0, 200.0]).paddingInner(0.25);
        assert!(band.bandWidth() > 0.0);
        assert_eq!(band.indexFor(band.bandStart(2) + 1.0), 2);
        assert_eq!(band.indexFor(-100.0), 0);
        assert_eq!(band.indexFor(1000.0), 3);
        let point = ScalePoint::new(5, [0.0, 100.0]);
        assert!((point.positionOf(2) - 50.0).abs() < 1e-6);
        assert_eq!(point.nearestIndex(63.0), 3);
    }

    #[test]
    fn ticks_and_domains_are_stable() {
        assert_eq!(niceStep(0.0), 1.0);
        assert!((niceStep(3.0) - 5.0).abs() < 1e-6);
        assert_eq!(linearTicks(0.0, 10.0, 2), vec![0.0, 5.0, 10.0]);
        assert_eq!(niceLinearDomain(1.0, 1.0, 4), (1.0, 2.0));
        assert_eq!(formatTick(1500.5), "1.5k");
        assert_eq!(formatTick(1500.0), "1500");
        assert_eq!(formatTick(3.0), "3");
        assert_eq!(labeledItems(10, 3), vec![0, 4, 9]);
        assert_eq!(seriesPalette(8), seriesPalette(0));
    }
}
