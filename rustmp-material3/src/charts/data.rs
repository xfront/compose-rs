//! 图表数据模型与选项：一个 [`ChartData`] 载荷覆盖所有图型。
//!
//! 对齐 compose-rs `widgets/chart.rs`，命名遵循工程 Java 风格（公开函数/字段 lowerCamelCase）。

use rustmp_runtime::prelude::Color;

/// 图型（21 种，与 compose-rs 通用图表引擎一致）。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ChartType {
    /// 折线。
    Line,
    /// 面积（半透明填充 + 描边）。
    Area,
    /// 平滑曲线（Catmull-Rom 采样）。
    Spline,
    /// 阶梯线。
    Step,
    /// 100% 堆叠面积。
    StackedArea100,
    /// 柱状。
    Bar,
    /// 堆叠柱。
    StackedBar,
    /// 分组柱。
    GroupedBar,
    /// 横向柱。
    HorizontalBar,
    /// 区间柱（`y` 为低值，`size` 为高值）。
    RangeBar,
    /// 直方图（按 `histogramBins` 聚合样本）。
    Histogram,
    /// 瀑布图。
    Waterfall,
    /// 饼图。
    Pie,
    /// 环形图。
    Donut,
    /// 漏斗图。
    Funnel,
    /// 散点图。
    Scatter,
    /// 气泡图（点大小随 `size` 变化）。
    Bubble,
    /// 雷达图。
    Radar,
    /// 径向柱图。
    RadialBar,
    /// K 线图（OHLC）。
    Candlestick,
    /// 桑基图。
    Sankey,
}

/// 数据点：`x` 为类目下标或连续值，`size` 为气泡/区间因子。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DataPoint {
    pub x: f32,
    pub y: f32,
    pub size: f32,
}

impl DataPoint {
    pub fn new(x: f32, y: f32) -> Self {
        Self { x, y, size: 1.0 }
    }

    /// 气泡点。
    pub fn bubble(x: f32, y: f32, size: f32) -> Self {
        Self { x, y, size }
    }
}

/// 数据系列；`color` 全透明时按调色板自动取色。
#[derive(Clone, Debug)]
pub struct ChartSeries {
    pub label: String,
    pub color: Color,
    pub points: Vec<DataPoint>,
}

impl ChartSeries {
    pub fn new(label: impl Into<String>, color: Color, points: Vec<DataPoint>) -> Self {
        Self { label: label.into(), color, points }
    }

    pub fn auto(label: impl Into<String>, points: Vec<DataPoint>) -> Self {
        Self::new(label, [0.0; 4], points)
    }

    /// 由 `(x, y)` 列表构造自动配色系列。
    pub fn of(label: impl Into<String>, points: Vec<(f32, f32)>) -> Self {
        Self::auto(
            label,
            points.into_iter().map(|(x, y)| DataPoint::new(x, y)).collect(),
        )
    }
}

/// 饼 / 环切片。
#[derive(Clone, Debug)]
pub struct PieSlice {
    pub label: String,
    pub value: f32,
    pub color: Color,
}

impl PieSlice {
    pub fn new(label: impl Into<String>, value: f32, color: Color) -> Self {
        Self { label: label.into(), value, color }
    }
}

/// K 线（OHLC）。
#[derive(Clone, Debug)]
pub struct Candle {
    pub label: String,
    pub open: f32,
    pub close: f32,
    pub high: f32,
    pub low: f32,
}

impl Candle {
    pub fn new(label: impl Into<String>, open: f32, close: f32, high: f32, low: f32) -> Self {
        Self { label: label.into(), open, close, high, low }
    }
}

/// 瀑布条目类型。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum WaterfallKind {
    Increase,
    Decrease,
    Total,
}

/// 瀑布条目。
#[derive(Clone, Debug)]
pub struct WaterfallEntry {
    pub label: String,
    pub value: f32,
    pub kind: WaterfallKind,
}

impl WaterfallEntry {
    pub fn new(label: impl Into<String>, value: f32, kind: WaterfallKind) -> Self {
        Self { label: label.into(), value, kind }
    }
}

/// 漏斗切片。
#[derive(Clone, Debug)]
pub struct FunnelSlice {
    pub label: String,
    pub value: f32,
    pub color: Color,
}

impl FunnelSlice {
    pub fn new(label: impl Into<String>, value: f32, color: Color) -> Self {
        Self { label: label.into(), value, color }
    }
}

/// 桑基节点。
#[derive(Clone, Debug)]
pub struct SankeyNode {
    pub label: String,
    pub value: f32,
}

impl SankeyNode {
    pub fn new(label: impl Into<String>, value: f32) -> Self {
        Self { label: label.into(), value }
    }
}

/// 桑基连线（下标指向节点集合）。
#[derive(Clone, Debug)]
pub struct SankeyLink {
    pub source: usize,
    pub target: usize,
    pub value: f32,
}

impl SankeyLink {
    pub fn new(source: usize, target: usize, value: f32) -> Self {
        Self { source, target, value }
    }
}

/// 图表数据载荷。
#[derive(Clone, Debug)]
pub enum ChartData {
    Series(Vec<ChartSeries>),
    Pie(Vec<PieSlice>),
    Candle(Vec<Candle>),
    Waterfall(Vec<WaterfallEntry>),
    Funnel(Vec<FunnelSlice>),
    Sankey { nodes: Vec<SankeyNode>, links: Vec<SankeyLink> },
}

impl ChartData {
    pub fn series(series: Vec<ChartSeries>) -> Self {
        ChartData::Series(series)
    }

    pub fn pie(slices: Vec<PieSlice>) -> Self {
        ChartData::Pie(slices)
    }

    pub fn candle(candles: Vec<Candle>) -> Self {
        ChartData::Candle(candles)
    }

    pub fn waterfall(entries: Vec<WaterfallEntry>) -> Self {
        ChartData::Waterfall(entries)
    }

    pub fn funnel(slices: Vec<FunnelSlice>) -> Self {
        ChartData::Funnel(slices)
    }

    pub fn sankey(nodes: Vec<SankeyNode>, links: Vec<SankeyLink>) -> Self {
        ChartData::Sankey { nodes, links }
    }
}

/// 图表选项；链式构建，所有字段均可直接结构体赋值。
#[derive(Clone, Debug)]
pub struct ChartOptions {
    pub title: Option<String>,
    pub showGrid: bool,
    pub showLegend: bool,
    pub showDataLabels: bool,
    /// 环形图内径比例（0~0.95）。
    pub donutRatio: f32,
    pub cornerRadius: f32,
    pub bandPadding: f32,
    pub yMin: Option<f32>,
    pub yMax: Option<f32>,
    pub yTickCount: usize,
    pub xLabels: Vec<String>,
    /// 非空时覆盖内置系列调色板。
    pub palette: Vec<Color>,
    pub histogramBins: usize,
    pub height: f32,
}

impl Default for ChartOptions {
    fn default() -> Self {
        Self {
            title: None,
            showGrid: true,
            showLegend: true,
            showDataLabels: false,
            donutRatio: 0.55,
            cornerRadius: 3.0,
            bandPadding: 0.25,
            yMin: None,
            yMax: None,
            yTickCount: 4,
            xLabels: Vec::new(),
            palette: Vec::new(),
            histogramBins: 8,
            height: 240.0,
        }
    }
}

impl ChartOptions {
    pub fn title(mut self, title: impl Into<String>) -> Self {
        self.title = Some(title.into());
        self
    }

    pub fn grid(mut self, enabled: bool) -> Self {
        self.showGrid = enabled;
        self
    }

    pub fn legend(mut self, enabled: bool) -> Self {
        self.showLegend = enabled;
        self
    }

    pub fn dataLabels(mut self, enabled: bool) -> Self {
        self.showDataLabels = enabled;
        self
    }

    pub fn donut(mut self, ratio: f32) -> Self {
        self.donutRatio = ratio.clamp(0.0, 0.95);
        self
    }

    pub fn cornerRadius(mut self, radius: f32) -> Self {
        self.cornerRadius = radius.max(0.0);
        self
    }

    pub fn bandPadding(mut self, padding: f32) -> Self {
        self.bandPadding = padding.clamp(0.0, 0.9);
        self
    }

    /// Y 轴显式值域；`None` 表示自动。
    pub fn yRange(mut self, min: f32, max: f32) -> Self {
        self.yMin = Some(min);
        self.yMax = Some(max);
        self
    }

    pub fn yTicks(mut self, count: usize) -> Self {
        self.yTickCount = count.max(1);
        self
    }

    pub fn xLabels(mut self, labels: Vec<String>) -> Self {
        self.xLabels = labels;
        self
    }

    pub fn palette(mut self, palette: Vec<Color>) -> Self {
        self.palette = palette;
        self
    }

    pub fn bins(mut self, count: usize) -> Self {
        self.histogramBins = count.max(1);
        self
    }

    pub fn height(mut self, height: f32) -> Self {
        self.height = height.max(40.0);
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn options_chain_and_data_constructors() {
        let opts = ChartOptions::default()
            .title("t")
            .grid(false)
            .legend(false)
            .dataLabels(true)
            .donut(0.8)
            .bandPadding(0.5)
            .yRange(-1.0, 1.0)
            .yTicks(2)
            .bins(4)
            .height(120.0);
        assert_eq!(opts.title.as_deref(), Some("t"));
        assert!(!opts.showGrid && !opts.showLegend && opts.showDataLabels);
        assert_eq!(opts.yMin, Some(-1.0));
        assert_eq!(opts.yTickCount, 2);
        assert_eq!(opts.histogramBins, 4);
        assert_eq!(opts.height, 120.0);
        let series = ChartSeries::of("s", vec![(0.0, 1.0)]);
        assert_eq!(series.color, [0.0; 4]);
        assert_eq!(series.points[0].size, 1.0);
        assert!(matches!(ChartData::series(vec![series]), ChartData::Series(_)));
    }
}
