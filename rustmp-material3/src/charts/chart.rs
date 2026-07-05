//! 通用图表引擎：一个 `Chart` 组合函数覆盖 21 种图型。
//!
//! 对齐 compose-rs `widgets/chart.rs` 的数据模型、比例尺、刻度/图例与几何；
//! 绘制改用 rustmp 的 `DrawCmd::{Rect, RRect, Text, Path}`，由 desktop valo 层直接渲染。

use rustmp_ui::Modifier;
use std::f32::consts::{FRAC_PI_2, TAU};

use rustmp_runtime::prelude::*;

use super::data::*;
use super::scales::*;
use crate::text::estimateTextWidth;
use crate::theme::{currentColorScheme, currentTypography, withAlpha, Color, ColorScheme};

const LEGEND_SWATCH: f32 = 12.0;
const LEGEND_ROW_H: f32 = 22.0;
const SPACE_XS: f32 = 4.0;
const SPACE_LG: f32 = 12.0;

/// `Chart(Modifier::new().offset(x, y).size(width, height), chartType, data, options)` — 通用图表。
#[allow(non_snake_case)]
#[composable]
pub fn Chart(modifier: Modifier, chartType: ChartType, data: ChartData, opts: ChartOptions) {
    let (x, y) = modifier.offsetValue();
    let width = modifier.fixedWidth().unwrap_or(0.0);
    let height = modifier.fixedHeight().unwrap_or(0.0);

    if width <= 0.0 || height <= 0.0 {
        return;
    }
    let canvas = Canvas::new(composer, currentColorScheme(), currentTypography());
    drawChart(&canvas, x, y, width, height, chartType, &data, &opts);
}

/// 绘制封装：把图型几何翻译成 rustmp 绘制命令。
struct Canvas {
    composer: Composer,
    colors: ColorScheme,
    labelSize: f32,
    mediumSize: f32,
    titleSize: f32,
}

impl Canvas {
    fn new(composer: Composer, colors: ColorScheme, typography: crate::theme::Typography) -> Self {
        Self {
            composer,
            labelSize: typography.labelSmall.fontSize,
            mediumSize: typography.labelMedium.fontSize,
            titleSize: typography.titleMedium.fontSize,
            colors,
        }
    }

    fn line(&self, x0: f32, y0: f32, x1: f32, y1: f32, color: Color, width: f32) {
        self.strokePath(&[(x0, y0), (x1, y1)], color, width);
    }

    fn strokePath(&self, points: &[(f32, f32)], color: Color, width: f32) {
        if points.len() < 2 || width <= 0.0 {
            return;
        }
        self.composer.draw(DrawCmd::Path {
            points: points.to_vec(),
            closed: false,
            fill: None,
            stroke: Some(color),
            strokeWidth: width,
        });
    }

    fn fillPath(&self, points: &[(f32, f32)], color: Color) {
        if points.len() < 3 {
            return;
        }
        self.composer.draw(DrawCmd::Path {
            points: points.to_vec(),
            closed: true,
            fill: Some(color),
            stroke: None,
            strokeWidth: 0.0,
        });
    }

    fn circle(&self, cx: f32, cy: f32, radius: f32, color: Color) {
        if radius <= 0.0 {
            return;
        }
        let mut points = Vec::with_capacity(24);
        for i in 0..24 {
            let angle = TAU * i as f32 / 24.0;
            points.push((cx + angle.cos() * radius, cy + angle.sin() * radius));
        }
        self.fillPath(&points, color);
    }

    fn rrect(&self, x: f32, y: f32, width: f32, height: f32, radius: f32, color: Color) {
        if width <= 0.0 || height <= 0.0 {
            return;
        }
        self.composer.draw(DrawCmd::RRect { x, y, width, height, radius, color });
    }

    fn text(&self, x: f32, y: f32, text: &str, size: f32, color: Color, maxWidth: f32) {
        let text = truncateToWidth(text, size, maxWidth);
        if text.is_empty() {
            return;
        }
        self.composer.draw(DrawCmd::Text { x, y, text, size, color });
    }

    fn label(&self, x: f32, y: f32, text: &str, maxWidth: f32) {
        self.text(x, y, text, self.labelSize, self.colors.onSurfaceVariant, maxWidth);
    }

    fn valueLabel(&self, x: f32, y: f32, text: &str, maxWidth: f32) {
        self.text(x, y, text, self.labelSize, self.colors.onSurface, maxWidth);
    }
}

/// 按估算字宽截断文本，避免长标签越出绘图区。
fn truncateToWidth(text: &str, size: f32, maxWidth: f32) -> String {
    if text.is_empty() || !maxWidth.is_finite() {
        return text.to_string();
    }
    if estimateTextWidth(text, size) <= maxWidth {
        return text.to_string();
    }
    let limit = (maxWidth - estimateTextWidth("…", size)).max(0.0);
    let mut out = String::new();
    for ch in text.chars() {
        if estimateTextWidth(&out, size) + estimateTextWidth(&ch.to_string(), size) > limit {
            break;
        }
        out.push(ch);
    }
    if out.is_empty() { "…".to_string() } else { format!("{}…", out) }
}

/// 笛卡尔绘图框架。
struct Frame {
    x0: f32,
    pw: f32,
    ph: f32,
    base: f32,
    yscale: ScaleLinear,
    nCat: usize,
}

/// 系列显式色优先，否则从选项调色板 / 内置调色板取色。
fn pickColor(color: Color, index: usize, opts: &ChartOptions) -> Color {
    if color[3] > 0.0 {
        return color;
    }
    if opts.palette.is_empty() {
        seriesPalette(index)
    } else {
        opts.palette[index % opts.palette.len()]
    }
}

fn applyYOpts(low: f32, high: f32, opts: &ChartOptions) -> (f32, f32) {
    let low = opts.yMin.unwrap_or(low);
    let high = opts.yMax.unwrap_or(high);
    if (high - low).abs() < 1e-6 { (low, low + 1.0) } else { (low, high) }
}

fn seriesDomain(series: &[ChartSeries]) -> (f32, f32) {
    let mut low = f32::MAX;
    let mut high = f32::MIN;
    for s in series {
        for p in &s.points {
            low = low.min(p.y);
            high = high.max(p.y);
        }
    }
    if low > high { (0.0, 1.0) } else { (low, high) }
}

fn stackedDomain(series: &[ChartSeries]) -> (f32, f32) {
    let count = series.iter().map(|s| s.points.len()).max().unwrap_or(0);
    let mut low = 0.0f32;
    let mut high = 0.0f32;
    for i in 0..count {
        let mut positive = 0.0f32;
        let mut negative = 0.0f32;
        for s in series {
            if let Some(p) = s.points.get(i) {
                if p.y >= 0.0 { positive += p.y; } else { negative += p.y; }
            }
        }
        high = high.max(positive);
        low = low.min(negative);
    }
    (low, high)
}

/// 主绘制分发：标题 → 图区 → 底部图例。
fn drawChart(
    canvas: &Canvas,
    x: f32,
    y: f32,
    width: f32,
    height: f32,
    chartType: ChartType,
    data: &ChartData,
    opts: &ChartOptions,
) {
    let mut top = y;
    if let Some(title) = &opts.title {
        let size = canvas.titleSize;
        canvas.text(x, top, title, size, canvas.colors.onSurface, width);
        top += size + 10.0;
    }
    let legendH = if opts.showLegend { LEGEND_ROW_H } else { 0.0 };
    let plotH = (height - (top - y) - legendH).max(24.0);

    match chartType {
        ChartType::Pie | ChartType::Donut => drawPie(canvas, x, top, width, plotH, chartType, data, opts),
        ChartType::Funnel => drawFunnel(canvas, x, top, width, plotH, data, opts),
        ChartType::Radar => drawRadar(canvas, x, top, width, plotH, data, opts),
        ChartType::RadialBar => drawRadialBar(canvas, x, top, width, plotH, data, opts),
        ChartType::Sankey => drawSankey(canvas, x, top, width, plotH, data),
        ChartType::Scatter | ChartType::Bubble => drawXY(canvas, x, top, width, plotH, chartType, data, opts),
        ChartType::HorizontalBar => drawHBar(canvas, x, top, width, plotH, data, opts),
        ChartType::Candlestick => drawCandlestick(canvas, x, top, width, plotH, data, opts),
        ChartType::Waterfall => drawWaterfall(canvas, x, top, width, plotH, data, opts),
        ChartType::Histogram => drawHistogram(canvas, x, top, width, plotH, data, opts),
        _ => drawCartesian(canvas, x, top, width, plotH, chartType, data, opts),
    }

    if opts.showLegend {
        let items = legendItems(data, opts);
        drawLegend(canvas, x, top + plotH, width, &items);
    }
}

fn legendItems(data: &ChartData, opts: &ChartOptions) -> Vec<(String, Color)> {
    match data {
        ChartData::Series(items) => items
            .iter()
            .enumerate()
            .map(|(i, s)| (s.label.clone(), pickColor(s.color, i, opts)))
            .collect(),
        ChartData::Pie(items) => items
            .iter()
            .enumerate()
            .map(|(i, s)| (s.label.clone(), pickColor(s.color, i, opts)))
            .collect(),
        ChartData::Funnel(items) => items
            .iter()
            .enumerate()
            .map(|(i, s)| (s.label.clone(), pickColor(s.color, i, opts)))
            .collect(),
        ChartData::Candle(_) => vec![("OHLC".to_string(), seriesPalette(0))],
        ChartData::Waterfall(_) => vec![
            ("增加".to_string(), seriesPalette(3)),
            ("减少".to_string(), seriesPalette(2)),
            ("合计".to_string(), seriesPalette(0)),
        ],
        ChartData::Sankey { nodes, .. } => nodes
            .iter()
            .enumerate()
            .map(|(i, node)| (node.label.clone(), seriesPalette(i)))
            .collect(),
    }
}

fn drawLegend(canvas: &Canvas, x: f32, y: f32, width: f32, items: &[(String, Color)]) {
    if items.is_empty() {
        return;
    }
    let size = canvas.labelSize;
    let widths: Vec<f32> = items.iter().map(|(label, _)| estimateTextWidth(label, size)).collect();
    let total: f32 = widths
        .iter()
        .map(|tw| LEGEND_SWATCH + SPACE_XS + tw + SPACE_LG)
        .sum();
    let mut cursor = x + (width - total).max(0.0) * 0.5;
    for ((label, color), tw) in items.iter().zip(widths) {
        canvas.rrect(cursor, y + (LEGEND_ROW_H - LEGEND_SWATCH) * 0.5, LEGEND_SWATCH, LEGEND_SWATCH, 2.0, *color);
        canvas.text(cursor + LEGEND_SWATCH + SPACE_XS, y + (LEGEND_ROW_H - size) * 0.5, label, size, canvas.colors.onSurfaceVariant, tw);
        cursor += LEGEND_SWATCH + SPACE_XS + tw + SPACE_LG;
    }
}

/// 绘制网格 / 坐标轴 / X 轴类目标签，返回绘图框架。
fn drawFrame(
    canvas: &Canvas,
    x: f32,
    y: f32,
    width: f32,
    height: f32,
    ymin: f32,
    ymax: f32,
    nCat: usize,
    labels: &[String],
    opts: &ChartOptions,
) -> Frame {
    let gutter = 36.0;
    let bottomPad = 20.0;
    let x0 = x + gutter;
    let y0 = y + 6.0;
    let pw = (width - gutter - 10.0).max(1.0);
    let ph = (height - 6.0 - bottomPad).max(1.0);
    let base = y0 + ph;
    let yscale = ScaleLinear::new([ymin, ymax], [base, y0]);

    if opts.showGrid {
        let ticks = yscale.ticks(opts.yTickCount);
        for tick in ticks {
            let gy = yscale.positionOf(tick);
            canvas.line(x0, gy, x0 + pw, gy, canvas.colors.outlineVariant, 1.0);
            canvas.label(x + 2.0, gy + 3.0, &formatTick(tick), gutter - 4.0);
        }
    }
    canvas.line(x0, y0, x0, base, canvas.colors.outline, 1.0);
    canvas.line(x0, base, x0 + pw, base, canvas.colors.outline, 1.0);

    if !labels.is_empty() && nCat > 0 {
        let step = pw / nCat as f32;
        let wanted = ((pw / 64.0).floor() as usize + 1).max(1);
        for index in labeledItems(nCat, wanted) {
            if index >= labels.len() { break; }
            canvas.label(x0 + index as f32 * step, base + 4.0, &labels[index], step);
        }
    }

    Frame { x0, pw, ph, base, yscale, nCat }
}

/// 折线 / 面积 / 柱 / 堆叠 / 分组 / 区间柱 / 100% 堆叠面积。
fn drawCartesian(
    canvas: &Canvas,
    x: f32,
    y: f32,
    width: f32,
    height: f32,
    chartType: ChartType,
    data: &ChartData,
    opts: &ChartOptions,
) {
    let series: &[ChartSeries] = match data {
        ChartData::Series(s) => s,
        _ => return,
    };
    if series.is_empty() {
        return;
    }
    let nCat = series.iter().map(|s| s.points.len()).max().unwrap_or(0);
    if nCat == 0 {
        return;
    }

    let (ymin, ymax) = match chartType {
        ChartType::StackedBar | ChartType::StackedArea100 => {
            let (low, high) = stackedDomain(series);
            if chartType == ChartType::StackedArea100 { (0.0, 1.0) } else { niceLinearDomain(low, high, opts.yTickCount) }
        }
        ChartType::Bar | ChartType::GroupedBar | ChartType::RangeBar => {
            let (low, high) = seriesDomain(series);
            applyYOpts(
                niceLinearDomain(low.min(0.0), high.max(0.0), opts.yTickCount).0,
                niceLinearDomain(low.min(0.0), high.max(0.0), opts.yTickCount).1,
                opts,
            )
        }
        _ => {
            let (low, high) = niceLinearDomain(seriesDomain(series).0, seriesDomain(series).1, opts.yTickCount);
            applyYOpts(low, high, opts)
        }
    };
    let frame = drawFrame(canvas, x, y, width, height, ymin, ymax, nCat, &opts.xLabels, opts);

    match chartType {
        ChartType::Line | ChartType::Spline | ChartType::Step => drawLineFamily(canvas, &frame, series, chartType, opts),
        ChartType::Area => drawArea(canvas, &frame, series, opts, false),
        ChartType::StackedArea100 => drawArea(canvas, &frame, series, opts, true),
        ChartType::RangeBar => drawRangeBar(canvas, &frame, series, opts),
        _ => drawBars(canvas, &frame, series, chartType, opts),
    }
}

fn drawLineFamily(
    canvas: &Canvas,
    frame: &Frame,
    series: &[ChartSeries],
    chartType: ChartType,
    opts: &ChartOptions,
) {
    let points = ScalePoint::new(frame.nCat, [frame.x0, frame.x0 + frame.pw]);
    for (si, s) in series.iter().enumerate() {
        let color = pickColor(s.color, si, opts);
        let raw: Vec<(f32, f32)> = s
            .points
            .iter()
            .enumerate()
            .map(|(i, p)| (points.positionOf(i), frame.yscale.positionOf(p.y)))
            .collect();
        if raw.len() < 2 {
            if let Some(p) = raw.first() {
                canvas.circle(p.0, p.1, 2.5, color);
            }
            continue;
        }
        let path = match chartType {
            ChartType::Spline => splinePoints(&raw, 12),
            ChartType::Step => stepPoints(&raw),
            _ => raw.clone(),
        };
        canvas.strokePath(&path, color, 2.0);
        if opts.showDataLabels {
            for (i, p) in s.points.iter().enumerate() {
                canvas.valueLabel(raw[i].0 - 12.0, raw[i].1 - 13.0, &formatTick(p.y), 40.0);
            }
        }
    }
}

fn stepPoints(points: &[(f32, f32)]) -> Vec<(f32, f32)> {
    let mut out = Vec::with_capacity(points.len() * 2);
    let mut previousY = points[0].1;
    for (i, point) in points.iter().enumerate() {
        if i == 0 {
            out.push(*point);
        } else {
            out.push((point.0, previousY));
            out.push(*point);
        }
        previousY = point.1;
    }
    out
}

/// Catmull-Rom 平滑采样。
fn splinePoints(points: &[(f32, f32)], perSegment: usize) -> Vec<(f32, f32)> {
    if points.len() < 3 {
        return points.to_vec();
    }
    let mut out = Vec::with_capacity(points.len() * perSegment);
    for i in 0..points.len() - 1 {
        let p0 = if i == 0 { points[0] } else { points[i - 1] };
        let p1 = points[i];
        let p2 = points[i + 1];
        let p3 = if i + 2 < points.len() { points[i + 2] } else { *points.last().unwrap() };
        for step in 0..perSegment {
            let t = step as f32 / perSegment as f32;
            let t2 = t * t;
            let t3 = t2 * t;
            let px = 0.5 * (2.0 * p1.0
                + (-p0.0 + p2.0) * t
                + (2.0 * p0.0 - 5.0 * p1.0 + 4.0 * p2.0 - p3.0) * t2
                + (-p0.0 + 3.0 * p1.0 - 3.0 * p2.0 + p3.0) * t3);
            let py = 0.5 * (2.0 * p1.1
                + (-p0.1 + p2.1) * t
                + (2.0 * p0.1 - 5.0 * p1.1 + 4.0 * p2.1 - p3.1) * t2
                + (-p0.1 + 3.0 * p1.1 - 3.0 * p2.1 + p3.1) * t3);
            out.push((px, py));
        }
    }
    out.push(*points.last().unwrap());
    out
}

fn drawArea(
    canvas: &Canvas,
    frame: &Frame,
    series: &[ChartSeries],
    opts: &ChartOptions,
    stack100: bool,
) {
    let points = ScalePoint::new(frame.nCat, [frame.x0, frame.x0 + frame.pw]);
    let mut cumulative = vec![0.0f32; frame.nCat];
    let mut totals = vec![0.0f32; frame.nCat];
    if stack100 {
        for s in series {
            for (i, p) in s.points.iter().enumerate() {
                if i < totals.len() { totals[i] += p.y.abs(); }
            }
        }
    }
    for (si, s) in series.iter().enumerate() {
        let color = pickColor(s.color, si, opts);
        let mut top = Vec::with_capacity(s.points.len());
        let mut bottom = Vec::with_capacity(s.points.len());
        for (i, p) in s.points.iter().enumerate() {
            let px = points.positionOf(i);
            let (value, baseValue) = if stack100 {
                let total = totals.get(i).copied().unwrap_or(1.0).max(1e-6);
                let fraction = p.y.abs() / total;
                let base = cumulative.get(i).copied().unwrap_or(0.0);
                cumulative[i] = base + fraction;
                (base + fraction, base)
            } else {
                (p.y, 0.0)
            };
            top.push((px, frame.yscale.positionOf(value)));
            bottom.push((px, frame.yscale.positionOf(baseValue)));
        }
        let mut polygon = top.clone();
        for point in bottom.iter().rev() {
            polygon.push(*point);
        }
        if polygon.len() >= 3 {
            canvas.fillPath(&polygon, withAlpha(color, 0.22));
        }
        canvas.strokePath(&top, color, 2.0);
    }
}

fn drawBars(
    canvas: &Canvas,
    frame: &Frame,
    series: &[ChartSeries],
    chartType: ChartType,
    opts: &ChartOptions,
) {
    let band = ScaleBand::new(frame.nCat, [frame.x0, frame.x0 + frame.pw])
        .paddingInner(opts.bandPadding)
        .paddingOuter(0.08);
    let stacked = chartType == ChartType::StackedBar;
    let seriesCount = series.len().max(1);
    let barWidth = if stacked {
        band.bandWidth()
    } else {
        (band.bandWidth() / seriesCount as f32).max(1.0)
    };
    let mut cumulative = vec![0.0f32; frame.nCat];
    for (si, s) in series.iter().enumerate() {
        let color = pickColor(s.color, si, opts);
        for (i, p) in s.points.iter().enumerate() {
            let (from, to) = if stacked {
                let base = cumulative.get(i).copied().unwrap_or(0.0);
                let top = base + p.y;
                cumulative[i] = top;
                (base, top)
            } else {
                (0.0, p.y)
            };
            let barX = if stacked {
                band.bandStart(i)
            } else {
                band.bandStart(i) + si as f32 * barWidth
            };
            let yTop = frame.yscale.positionOf(to.max(from));
            let yBottom = frame.yscale.positionOf(to.min(from));
            let barHeight = (yBottom - yTop).abs();
            if barHeight > 0.0 {
                canvas.rrect(barX, yTop, barWidth, barHeight, opts.cornerRadius, color);
            }
            if opts.showDataLabels {
                canvas.valueLabel(barX - 4.0, yTop - 12.0, &formatTick(p.y), barWidth + 8.0);
            }
        }
    }
}

/// 区间柱：`y` = 低值，`size` = 高值。
fn drawRangeBar(canvas: &Canvas, frame: &Frame, series: &[ChartSeries], opts: &ChartOptions) {
    let band = ScaleBand::new(frame.nCat, [frame.x0, frame.x0 + frame.pw])
        .paddingInner(opts.bandPadding)
        .paddingOuter(0.08);
    for (si, s) in series.iter().enumerate() {
        let color = pickColor(s.color, si, opts);
        for (i, p) in s.points.iter().enumerate() {
            let high = p.size.max(p.y);
            let yHigh = frame.yscale.positionOf(high);
            let yLow = frame.yscale.positionOf(p.y);
            canvas.rrect(
                band.bandStart(i),
                yHigh,
                band.bandWidth(),
                (yLow - yHigh).abs(),
                opts.cornerRadius,
                withAlpha(color, 0.75),
            );
        }
    }
}

/// 散点 / 气泡（连续 X 轴）。
fn drawXY(
    canvas: &Canvas,
    x: f32,
    y: f32,
    width: f32,
    height: f32,
    chartType: ChartType,
    data: &ChartData,
    opts: &ChartOptions,
) {
    let series: &[ChartSeries] = match data {
        ChartData::Series(s) => s,
        _ => return,
    };
    let mut xlo = f32::MAX;
    let mut xhi = f32::MIN;
    for s in series {
        for p in &s.points {
            xlo = xlo.min(p.x);
            xhi = xhi.max(p.x);
        }
    }
    if xlo > xhi {
        return;
    }
    let (xlo, xhi) = niceLinearDomain(xlo, xhi, opts.yTickCount);
    let (ylo, yhi) = seriesDomain(series);
    let (ylo, yhi) = niceLinearDomain(ylo, yhi, opts.yTickCount);
    let (ylo, yhi) = applyYOpts(ylo, yhi, opts);
    let frame = drawFrame(canvas, x, y, width, height, ylo, yhi, 0, &[], opts);
    let xs = ScaleLinear::new([xlo, xhi], [frame.x0, frame.x0 + frame.pw]);
    for (si, s) in series.iter().enumerate() {
        let color = pickColor(s.color, si, opts);
        for p in &s.points {
            let radius = if chartType == ChartType::Bubble {
                (2.0 + p.size * 2.5).min(18.0)
            } else {
                3.0
            };
            canvas.circle(xs.positionOf(p.x), frame.yscale.positionOf(p.y), radius, withAlpha(color, 0.85));
        }
    }
}

/// 横向柱状图。
fn drawHBar(canvas: &Canvas, x: f32, y: f32, width: f32, height: f32, data: &ChartData, opts: &ChartOptions) {
    let series: &[ChartSeries] = match data {
        ChartData::Series(s) => s,
        _ => return,
    };
    let count = series.iter().map(|s| s.points.len()).max().unwrap_or(0);
    if count == 0 {
        return;
    }
    let (low, high) = seriesDomain(series);
    let vmax = niceLinearDomain(low.max(0.0), high, opts.yTickCount).1;
    let gutter = 56.0;
    let x0 = x + gutter;
    let plotWidth = (width - gutter - 44.0).max(1.0);
    let rowHeight = height / count as f32;
    for (si, s) in series.iter().enumerate() {
        let color = pickColor(s.color, si, opts);
        for (i, p) in s.points.iter().enumerate() {
            let cy = y + i as f32 * rowHeight + rowHeight * 0.5;
            let barWidth = (p.y / vmax.max(1e-6)).clamp(0.0, 1.0) * plotWidth;
            canvas.rrect(x0, cy - rowHeight * 0.28, barWidth, rowHeight * 0.56, opts.cornerRadius, color);
            if let Some(label) = opts.xLabels.get(i) {
                canvas.label(x, cy - 6.0, label, gutter - 6.0);
            }
            canvas.valueLabel(x0 + barWidth + 4.0, cy - 6.0, &formatTick(p.y), 40.0);
        }
    }
}

/// 直方图：把样本聚合到分箱。
fn drawHistogram(canvas: &Canvas, x: f32, y: f32, width: f32, height: f32, data: &ChartData, opts: &ChartOptions) {
    let series: &[ChartSeries] = match data {
        ChartData::Series(s) => s,
        _ => return,
    };
    let samples: Vec<f32> = series.iter().flat_map(|s| s.points.iter().map(|p| p.y)).collect();
    if samples.is_empty() {
        return;
    }
    let low = samples.iter().cloned().fold(f32::MAX, f32::min);
    let high = samples.iter().cloned().fold(f32::MIN, f32::max);
    let bins = opts.histogramBins.max(1);
    let span = (high - low).abs().max(1e-6);
    let mut counts = vec![0usize; bins];
    for value in &samples {
        let index = (((value - low) / span) * (bins - 1) as f32).round().max(0.0) as usize;
        counts[index.min(bins - 1)] += 1;
    }
    let maxCount = counts.iter().cloned().max().unwrap_or(1) as f32;
    let vmax = niceLinearDomain(0.0, maxCount, opts.yTickCount).1;
    let frame = drawFrame(canvas, x, y, width, height, 0.0, vmax, bins, &[], opts);
    let band = ScaleBand::new(bins, [frame.x0, frame.x0 + frame.pw])
        .paddingInner(0.08)
        .paddingOuter(0.04);
    for (i, count) in counts.iter().enumerate() {
        let barHeight = (*count as f32 / vmax.max(1e-6)) * frame.ph;
        canvas.rrect(band.bandStart(i), frame.base - barHeight, band.bandWidth(), barHeight, opts.cornerRadius, seriesPalette(1));
        canvas.valueLabel(band.bandStart(i), frame.base - barHeight - 12.0, &format!("{}", count), band.bandWidth());
    }
}

/// 瀑布图。
fn drawWaterfall(canvas: &Canvas, x: f32, y: f32, width: f32, height: f32, data: &ChartData, opts: &ChartOptions) {
    let entries: &[WaterfallEntry] = match data {
        ChartData::Waterfall(e) => e,
        _ => return,
    };
    if entries.is_empty() {
        return;
    }
    let mut cumulative = 0.0f32;
    let mut lows = Vec::with_capacity(entries.len());
    let mut highs = Vec::with_capacity(entries.len());
    for entry in entries {
        let (low, high) = match entry.kind {
            WaterfallKind::Total => (0.0, entry.value),
            WaterfallKind::Increase => (cumulative, cumulative + entry.value),
            WaterfallKind::Decrease => (cumulative + entry.value, cumulative),
        };
        cumulative = if entry.kind == WaterfallKind::Total { entry.value } else { high.max(low) };
        lows.push(low);
        highs.push(high);
    }
    let low = lows.iter().cloned().fold(f32::MAX, f32::min);
    let high = highs.iter().cloned().fold(f32::MIN, f32::max);
    let (low, high) = niceLinearDomain(low.min(0.0), high, opts.yTickCount);
    let labels: Vec<String> = entries.iter().map(|e| e.label.clone()).collect();
    let frame = drawFrame(canvas, x, y, width, height, low, high, entries.len(), &labels, opts);
    let band = ScaleBand::new(entries.len(), [frame.x0, frame.x0 + frame.pw])
        .paddingInner(opts.bandPadding)
        .paddingOuter(0.08);
    for (i, entry) in entries.iter().enumerate() {
        let color = match entry.kind {
            WaterfallKind::Total => seriesPalette(0),
            WaterfallKind::Increase => seriesPalette(3),
            WaterfallKind::Decrease => seriesPalette(2),
        };
        let yTop = frame.yscale.positionOf(highs[i]);
        let yBottom = frame.yscale.positionOf(lows[i]);
        canvas.rrect(band.bandStart(i), yTop, band.bandWidth(), (yBottom - yTop).abs(), opts.cornerRadius, color);
        if opts.showDataLabels {
            canvas.valueLabel(band.bandStart(i) - 4.0, yTop - 12.0, &formatTick(entry.value), band.bandWidth() + 8.0);
        }
    }
}

/// K 线图（OHLC）。
fn drawCandlestick(canvas: &Canvas, x: f32, y: f32, width: f32, height: f32, data: &ChartData, opts: &ChartOptions) {
    let candles: &[Candle] = match data {
        ChartData::Candle(c) => c,
        _ => return,
    };
    if candles.is_empty() {
        return;
    }
    let low = candles.iter().map(|c| c.low).fold(f32::MAX, f32::min);
    let high = candles.iter().map(|c| c.high).fold(f32::MIN, f32::max);
    let (low, high) = niceLinearDomain(low, high, opts.yTickCount);
    let labels: Vec<String> = candles.iter().map(|c| c.label.clone()).collect();
    let frame = drawFrame(canvas, x, y, width, height, low, high, candles.len(), &labels, opts);
    let band = ScaleBand::new(candles.len(), [frame.x0, frame.x0 + frame.pw])
        .paddingInner(opts.bandPadding)
        .paddingOuter(0.08);
    let up = seriesPalette(3);
    let down = seriesPalette(2);
    for (i, candle) in candles.iter().enumerate() {
        let center = band.bandCenter(i);
        let bodyWidth = (band.bandWidth() * 0.6).max(1.5);
        let color = if candle.close >= candle.open { up } else { down };
        canvas.line(
            center,
            frame.yscale.positionOf(candle.high),
            center,
            frame.yscale.positionOf(candle.low),
            color,
            1.2,
        );
        let openY = frame.yscale.positionOf(candle.open);
        let closeY = frame.yscale.positionOf(candle.close);
        canvas.rrect(
            center - bodyWidth * 0.5,
            openY.min(closeY),
            bodyWidth,
            (closeY - openY).abs().max(1.0),
            1.0,
            color,
        );
    }
}

/// 饼 / 环形图。
fn drawPie(
    canvas: &Canvas,
    x: f32,
    y: f32,
    width: f32,
    height: f32,
    chartType: ChartType,
    data: &ChartData,
    opts: &ChartOptions,
) {
    let slices: &[PieSlice] = match data {
        ChartData::Pie(s) => s,
        _ => return,
    };
    let total: f32 = slices.iter().map(|s| s.value.max(0.0)).sum();
    if total <= 0.0 {
        return;
    }
    let cx = x + width * 0.5;
    let cy = y + height * 0.5;
    let radius = (height.min(width) * 0.42).max(8.0);
    let inner = if chartType == ChartType::Donut { radius * opts.donutRatio } else { 0.0 };
    let mut angle = -FRAC_PI_2;
    for (i, slice) in slices.iter().enumerate() {
        let fraction = (slice.value.max(0.0) / total).clamp(0.0, 1.0);
        let next = angle + fraction * TAU;
        let color = pickColor(slice.color, i, opts);
        if inner > 0.0 {
            canvas.fillPath(&annularSector(cx, cy, radius, inner, angle, next), color);
        } else {
            let mut points = vec![(cx, cy)];
            for step in 0..=24 {
                let t = angle + (next - angle) * (step as f32 / 24.0);
                points.push((cx + t.cos() * radius, cy + t.sin() * radius));
            }
            canvas.fillPath(&points, color);
        }
        if fraction >= 0.05 && radius - inner > 24.0 {
            let middle = angle + (next - angle) * 0.5;
            let distance = (radius + inner) * 0.5;
            canvas.text(
                cx + middle.cos() * distance - 14.0,
                cy + middle.sin() * distance - 6.0,
                &format!("{:.0}%", fraction * 100.0),
                canvas.mediumSize,
                canvas.colors.onSurface,
                40.0,
            );
        }
        angle = next;
    }
}

fn annularSector(cx: f32, cy: f32, outer: f32, inner: f32, from: f32, to: f32) -> Vec<(f32, f32)> {
    let steps = 24;
    let mut points = Vec::with_capacity(steps * 2 + 2);
    for step in 0..=steps {
        let angle = from + (to - from) * (step as f32 / steps as f32);
        points.push((cx + angle.cos() * outer, cy + angle.sin() * outer));
    }
    for step in (0..=steps).rev() {
        let angle = from + (to - from) * (step as f32 / steps as f32);
        points.push((cx + angle.cos() * inner, cy + angle.sin() * inner));
    }
    points
}

/// 漏斗图。
fn drawFunnel(canvas: &Canvas, x: f32, y: f32, width: f32, height: f32, data: &ChartData, opts: &ChartOptions) {
    let slices: &[FunnelSlice] = match data {
        ChartData::Funnel(s) => s,
        _ => return,
    };
    if slices.is_empty() {
        return;
    }
    let total: f32 = slices.iter().map(|s| s.value.max(0.0)).sum();
    if total <= 0.0 {
        return;
    }
    let rowHeight = height / slices.len() as f32;
    let maxWidth = width * 0.72;
    let center = x + width * 0.5;
    for (i, slice) in slices.iter().enumerate() {
        let fraction = (slice.value.max(0.0) / total).clamp(0.0, 1.0);
        let widthTop = maxWidth * fraction;
        let nextFraction = slices
            .get(i + 1)
            .map(|next| (next.value.max(0.0) / total).clamp(0.0, 1.0))
            .unwrap_or(fraction);
        let widthBottom = maxWidth * nextFraction;
        let top = y + i as f32 * rowHeight + rowHeight * 0.12;
        let bandHeight = rowHeight * 0.76;
        canvas.fillPath(
            &[
                (center - widthTop * 0.5, top),
                (center + widthTop * 0.5, top),
                (center + widthBottom * 0.5, top + bandHeight),
                (center - widthBottom * 0.5, top + bandHeight),
            ],
            pickColor(slice.color, i, opts),
        );
        canvas.text(x + 2.0, top + bandHeight * 0.5 - 6.0, &slice.label, canvas.labelSize, canvas.colors.onSurface, width * 0.26);
        canvas.text(
            x + width - 54.0,
            top + bandHeight * 0.5 - 6.0,
            &format!("{:.0}", slice.value),
            canvas.mediumSize,
            canvas.colors.onSurface,
            52.0,
        );
    }
}

/// 雷达图。
fn drawRadar(canvas: &Canvas, x: f32, y: f32, width: f32, height: f32, data: &ChartData, opts: &ChartOptions) {
    let series: &[ChartSeries] = match data {
        ChartData::Series(s) => s,
        _ => return,
    };
    let axes = series.iter().map(|s| s.points.len()).max().unwrap_or(0);
    if axes < 3 {
        return;
    }
    let cx = x + width * 0.5;
    let cy = y + height * 0.5;
    let radius = (height.min(width) * 0.36).max(10.0);
    let vmax = series
        .iter()
        .flat_map(|s| s.points.iter().map(|p| p.y))
        .fold(0.0f32, f32::max)
        .max(1e-6);

    for level in 1..=4 {
        let ringRadius = radius * level as f32 / 4.0;
        let points: Vec<(f32, f32)> = (0..axes)
            .map(|i| {
                let angle = -FRAC_PI_2 + i as f32 / axes as f32 * TAU;
                (cx + angle.cos() * ringRadius, cy + angle.sin() * ringRadius)
            })
            .collect();
        canvas.strokePath(&points, canvas.colors.outlineVariant, 1.0);
    }
    for i in 0..axes {
        let angle = -FRAC_PI_2 + i as f32 / axes as f32 * TAU;
        canvas.line(cx, cy, cx + angle.cos() * radius, cy + angle.sin() * radius, canvas.colors.outlineVariant, 1.0);
    }
    for (si, s) in series.iter().enumerate() {
        let color = pickColor(s.color, si, opts);
        let points: Vec<(f32, f32)> = s
            .points
            .iter()
            .enumerate()
            .map(|(i, p)| {
                let angle = -FRAC_PI_2 + i as f32 / axes as f32 * TAU;
                let pointRadius = radius * (p.y / vmax).clamp(0.0, 1.0);
                (cx + angle.cos() * pointRadius, cy + angle.sin() * pointRadius)
            })
            .collect();
        if points.len() >= 3 {
            canvas.fillPath(&points, withAlpha(color, 0.22));
        }
        canvas.strokePath(&points, color, 2.0);
    }
    for (i, label) in opts.xLabels.iter().take(axes).enumerate() {
        let angle = -FRAC_PI_2 + i as f32 / axes as f32 * TAU;
        canvas.label(
            cx + angle.cos() * (radius + 14.0) - 24.0,
            cy + angle.sin() * (radius + 14.0) - 6.0,
            label,
            48.0,
        );
    }
}

/// 径向柱图。
fn drawRadialBar(canvas: &Canvas, x: f32, y: f32, width: f32, height: f32, data: &ChartData, opts: &ChartOptions) {
    let series: &[ChartSeries] = match data {
        ChartData::Series(s) => s,
        _ => return,
    };
    let count = series.iter().map(|s| s.points.len()).max().unwrap_or(0);
    if count == 0 {
        return;
    }
    let cx = x + width * 0.5;
    let cy = y + height * 0.5;
    let outer = (height.min(width) * 0.40).max(10.0);
    let inner = outer * 0.42;
    let vmax = series
        .iter()
        .flat_map(|s| s.points.iter().map(|p| p.y))
        .fold(0.0f32, f32::max)
        .max(1e-6);
    for (si, s) in series.iter().enumerate() {
        let color = pickColor(s.color, si, opts);
        for (i, p) in s.points.iter().enumerate() {
            let fraction = (p.y / vmax).clamp(0.0, 1.0);
            let start = -FRAC_PI_2 + i as f32 / count as f32 * TAU;
            let end = start + (TAU / count as f32) * 0.78;
            let innerRadius = inner + (outer - inner) * fraction;
            let mut points = Vec::with_capacity(34);
            for step in 0..=16 {
                let angle = start + (end - start) * (step as f32 / 16.0);
                points.push((cx + angle.cos() * outer, cy + angle.sin() * outer));
            }
            for step in (0..=16).rev() {
                let angle = start + (end - start) * (step as f32 / 16.0);
                points.push((cx + angle.cos() * innerRadius, cy + angle.sin() * innerRadius));
            }
            canvas.fillPath(&points, color);
        }
    }
}

const SANKEY_NODE_W: f32 = 16.0;
const SANKEY_NODE_PAD: f32 = 12.0;

fn sankeyLerp(from: f32, to: f32, t: f32) -> f32 {
    from + (to - from) * t
}

/// 桑基图：最长路径分层 → 列内堆叠居中 → smoothstep 缎带。
fn drawSankey(canvas: &Canvas, x: f32, y: f32, width: f32, height: f32, data: &ChartData) {
    let (nodes, links) = match data {
        ChartData::Sankey { nodes, links } => (nodes, links),
        _ => return,
    };
    let count = nodes.len();
    if count == 0 {
        return;
    }
    let mut depth = vec![0usize; count];
    for _ in 0..=count {
        let mut changed = false;
        for link in links {
            if link.source < count && link.target < count && depth[link.target] < depth[link.source] + 1 {
                depth[link.target] = depth[link.source] + 1;
                changed = true;
            }
        }
        if !changed { break; }
    }
    let columns = depth.iter().cloned().max().unwrap_or(0) + 1;
    let mut members: Vec<Vec<usize>> = vec![Vec::new(); columns];
    for i in 0..count {
        members[depth[i]].push(i);
    }
    let mut columnSum = vec![0.0f32; columns];
    for i in 0..count {
        columnSum[depth[i]] += nodes[i].value.max(0.0);
    }
    let contentX = x + 12.0;
    let contentWidth = (width - 24.0).max(0.0);
    let contentTop = y;
    let contentBottom = y + height;
    let mut scale = f32::INFINITY;
    for column in 0..columns {
        let len = members[column].len();
        if len == 0 || columnSum[column] <= 0.0 {
            continue;
        }
        let available = (contentBottom - contentTop) - (len as f32 - 1.0) * SANKEY_NODE_PAD;
        if available > 0.0 {
            scale = scale.min(available / columnSum[column]);
        }
    }
    if !scale.is_finite() {
        scale = 1.0;
    }
    let columnX = |column: usize| -> f32 {
        if columns <= 1 {
            contentX
        } else {
            contentX + (contentWidth - SANKEY_NODE_W) * column as f32 / (columns - 1) as f32
        }
    };
    let heights: Vec<f32> = (0..count)
        .map(|i| (nodes[i].value.max(0.0) * scale).max(2.0))
        .collect();
    let mut positions = vec![(0.0f32, 0.0f32); count];
    for column in 0..columns {
        let mut cursor = contentTop;
        for &i in &members[column] {
            positions[i] = (columnX(column), cursor);
            cursor += heights[i] + SANKEY_NODE_PAD;
        }
        let last = cursor - SANKEY_NODE_PAD;
        let offset = (contentBottom - last) * 0.5;
        if offset > 0.0 {
            for &i in &members[column] {
                positions[i].1 += offset;
            }
        }
    }

    let mut sourceCursor = vec![0.0f32; count];
    let mut targetCursor = vec![0.0f32; count];
    for i in 0..count {
        sourceCursor[i] = positions[i].1;
        targetCursor[i] = positions[i].1;
    }
    let steps = 24usize;
    for link in links {
        if link.source >= count || link.target >= count {
            continue;
        }
        let ribbon = (link.value.max(0.0) * scale).max(1.0);
        let sourceX = positions[link.source].0 + SANKEY_NODE_W;
        let targetX = positions[link.target].0;
        let sourceY = sourceCursor[link.source];
        let targetY = targetCursor[link.target];
        sourceCursor[link.source] += ribbon;
        targetCursor[link.target] += ribbon;
        let mut polygon = Vec::with_capacity(steps * 2 + 2);
        for step in 0..=steps {
            let t = step as f32 / steps as f32;
            let smooth = 3.0 * t * t - 2.0 * t * t * t;
            polygon.push((sankeyLerp(sourceX, targetX, t), sourceY + (targetY - sourceY) * smooth));
        }
        for step in (0..=steps).rev() {
            let t = step as f32 / steps as f32;
            let smooth = 3.0 * t * t - 2.0 * t * t * t;
            polygon.push((sankeyLerp(sourceX, targetX, t), sourceY + (targetY - sourceY) * smooth + ribbon));
        }
        canvas.fillPath(&polygon, withAlpha(seriesPalette(link.source), 0.35));
    }

    for i in 0..count {
        canvas.rrect(positions[i].0, positions[i].1, SANKEY_NODE_W, heights[i], 2.0, canvas.colors.onSurfaceVariant);
        let middle = positions[i].1 + heights[i] * 0.5;
        if depth[i] < columns / 2 {
            canvas.text(positions[i].0 + SANKEY_NODE_W + 4.0, middle, &nodes[i].label, canvas.labelSize, canvas.colors.onSurface, f32::INFINITY);
        } else {
            let textWidth = estimateTextWidth(&nodes[i].label, canvas.labelSize);
            canvas.text(positions[i].0 - 4.0 - textWidth, middle, &nodes[i].label, canvas.labelSize, canvas.colors.onSurface, f32::INFINITY);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::{lightColorScheme, MaterialTheme, Shapes, Typography};
    use rustmp_runtime::runtime::ComposeContext;

    fn render<F: FnOnce()>(content: F) -> Vec<DrawCmd> {
        let context = ComposeContext::new();
        let window = context.createWindow();
        context.recompose(window, |_| {
            rustmp_call!(
                MaterialTheme,
                lightColorScheme(),
                Typography::default(),
                Shapes::default(),
                content
            );
        });
        context.drawCommands(window)
    }

    fn renderChart(chartType: ChartType, data: ChartData, opts: ChartOptions) -> Vec<DrawCmd> {
        render(move || {
            rustmp_call!(Chart, Modifier::new().offset(0.0_f32, 0.0_f32).size(320.0_f32, 240.0_f32), chartType, data, opts);
        })
    }

    fn series() -> ChartData {
        ChartData::series(vec![
            ChartSeries::of("线上", vec![(0.0, 3.0), (1.0, 7.0), (2.0, 5.0), (3.0, 9.0)]),
            ChartSeries::of("线下", vec![(0.0, 2.0), (1.0, 4.0), (2.0, 6.0), (3.0, 3.0)]),
        ])
    }

    #[test]
    fn every_chart_type_renders_commands() {
        let types = [
            ChartType::Line, ChartType::Area, ChartType::Spline, ChartType::Step,
            ChartType::StackedArea100, ChartType::Bar, ChartType::StackedBar, ChartType::GroupedBar,
            ChartType::HorizontalBar, ChartType::RangeBar, ChartType::Histogram, ChartType::Waterfall,
            ChartType::Pie, ChartType::Donut, ChartType::Funnel, ChartType::Scatter, ChartType::Bubble,
            ChartType::Radar, ChartType::RadialBar, ChartType::Candlestick, ChartType::Sankey,
        ];
        let cases: Vec<(ChartType, ChartData, ChartOptions)> = types
            .iter()
            .map(|&chartType| {
                let data = match chartType {
                    ChartType::Pie | ChartType::Donut => ChartData::pie(vec![
                        PieSlice::new("A", 3.0, [0.0; 4]),
                        PieSlice::new("B", 7.0, [0.0; 4]),
                    ]),
                    ChartType::Funnel => ChartData::funnel(vec![
                        FunnelSlice::new("A", 8.0, [0.0; 4]),
                        FunnelSlice::new("B", 5.0, [0.0; 4]),
                    ]),
                    ChartType::Waterfall => ChartData::waterfall(vec![
                        WaterfallEntry::new("start", 10.0, WaterfallKind::Total),
                        WaterfallEntry::new("plus", 5.0, WaterfallKind::Increase),
                        WaterfallEntry::new("minus", -3.0, WaterfallKind::Decrease),
                    ]),
                    ChartType::Candlestick => ChartData::candle(vec![
                        Candle::new("D1", 10.0, 12.0, 13.0, 9.0),
                        Candle::new("D2", 12.0, 11.0, 14.0, 10.0),
                    ]),
                    ChartType::Sankey => ChartData::sankey(
                        vec![SankeyNode::new("a", 8.0), SankeyNode::new("b", 5.0), SankeyNode::new("c", 8.0)],
                        vec![SankeyLink::new(0, 1, 5.0), SankeyLink::new(0, 2, 3.0), SankeyLink::new(1, 2, 5.0)],
                    ),
                    _ => series(),
                };
                let opts = ChartOptions::default()
                    .title("chart")
                    .xLabels(vec!["a".into(), "b".into(), "c".into(), "d".into()]);
                (chartType, data, opts)
            })
            .collect();
        assert_eq!(cases.len(), 21);
        for (chartType, data, opts) in cases {
            let commands = renderChart(chartType, data, opts);
            assert!(!commands.is_empty(), "{:?} 应产生绘制命令", chartType);
            let hasText = commands.iter().any(|c| matches!(c, DrawCmd::Text { .. }));
            assert!(hasText, "{:?} 应绘制标题/刻度/图例文本", chartType);
        }
    }

    #[test]
    fn legend_and_axis_labels_are_drawn() {
        let commands = renderChart(
            ChartType::GroupedBar,
            series(),
            ChartOptions::default().title("销售").xLabels(vec!["Q1".into(), "Q2".into(), "Q3".into(), "Q4".into()]),
        );
        let texts: Vec<String> = commands
            .iter()
            .filter_map(|c| match c { DrawCmd::Text { text, .. } => Some(text.clone()), _ => None })
            .collect();
        assert!(texts.contains(&"销售".to_string()));
        assert!(texts.contains(&"线上".to_string()));
        assert!(texts.contains(&"Q1".to_string()));
    }

    #[test]
    fn grouped_bars_share_baseline_and_scale_with_values() {
        let commands = renderChart(ChartType::GroupedBar, series(), ChartOptions::default().legend(false));
        let bars: Vec<(f32, f32, f32)> = commands
            .iter()
            .filter_map(|c| match c {
                DrawCmd::RRect { x, y, height, radius, .. } if *height > 2.0 && *radius > 0.0 => Some((*x, *y, *height)),
                _ => None,
            })
            .collect();
        assert_eq!(bars.len(), 8);
        for (_, y, height) in &bars {
            assert!((y + height - 220.0).abs() < 0.01, "柱底应贴合 X 轴");
        }
        assert!(bars[1].2 > bars[0].2);
    }

    #[test]
    fn pie_and_donut_emit_filled_paths() {
        let data = ChartData::pie(vec![
            PieSlice::new("A", 1.0, [0.0; 4]),
            PieSlice::new("B", 2.0, [0.0; 4]),
        ]);
        let commands = renderChart(ChartType::Donut, data, ChartOptions::default().legend(false));
        let paths: Vec<usize> = commands
            .iter()
            .filter_map(|c| match c {
                DrawCmd::Path { closed, fill: Some(_), points, .. } if *closed => Some(points.len()),
                _ => None,
            })
            .collect();
        assert_eq!(paths.len(), 2);
        assert!(paths.iter().all(|len| *len == 50));
    }
}
