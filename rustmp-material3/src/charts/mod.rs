//! 通用图表层：数据与样式模型、比例尺、21 种图型的统一绘制入口。
//!
//! 目录职责对齐 compose-rs `widgets/chart.rs`：
//! - `data`：图型、数据载荷与选项；
//! - `scales`：比例尺与刻度计算（纯函数）；
//! - `chart`：`Chart` 组合函数与绘制引擎；
//! - `bar_chart`：`BarChart` 轻量柱形图（原 `data` 模块，统一归入图表层）。

mod bar_chart;
mod chart;
mod data;
mod scales;

pub use bar_chart::BarChart;
pub use chart::Chart;
pub use data::*;
pub use scales::*;
