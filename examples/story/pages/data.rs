//! Data 组：Lists / DataTable & DescriptionList / BarChart & Stepper。

use crate::common::*;
use crate::prelude::*;
use examples::story_i18n::tr;

pub(crate) fn page_lists(env: &PageEnv, rect: DockRect) {
    let (x, y, w, _h) = rect;
    let scheme = currentColorScheme();
    let sel = env.page.get();

    groupBox(x, y, w, 216.0, "List · GridView");
    let items: Vec<String> = ["Dashboard", "Projects", "Timeline", "Bookmarks"]
        .iter()
        .map(|s| s.to_string())
        .collect();
    List(items.as_slice(), sel % items.len(), x + 16.0, y + 44.0, (w - 44.0) * 0.42);
    let gx = x + 24.0 + (w - 44.0) * 0.42;
    if gx + 200.0 < x + w {
        GridView(items.as_slice(), 2, 1, gx, y + 44.0, (x + w - gx - 16.0).max(150.0), 64.0);
    } else {
        drawText(&tr("GridView ▸ (widen panel to view)"), gx, y + 60.0, 12.0, scheme.onSurfaceVariant);
    }

    groupBox(x, y + 232.0, w, 220.0, "ListCustom · TreeView");
    let custom: Vec<ListItemData> = vec![
        ListItemData { primary: "Inbox".into(), secondary: Some("14 unread".into()), leading: Some("▣".into()), trailing: Some("›".into()) },
        ListItemData { primary: "Drafts".into(), secondary: Some("3 items".into()), leading: Some("✎".into()), trailing: Some("›".into()) },
    ];
    ListCustom(custom.as_slice(), sel % custom.len(), x + 16.0, y + 276.0, (w - 44.0) * 0.46);
    let tx = x + 24.0 + (w - 44.0) * 0.46;
    let rows: Vec<TreeRow> = vec![
        TreeRow::new("src", 0),
        TreeRow::new("story", 1),
        TreeRow::new("main.rs", 2),
        TreeRow::new("shell.rs", 2),
    ];
    if tx + 180.0 < x + w {
        TreeView(rows.as_slice(), 1, tx, y + 276.0, (x + w - tx - 16.0).max(150.0));
    }
}

pub(crate) fn page_tables(_env: &PageEnv, rect: DockRect) {
    let (x, y, w, _h) = rect;

    groupBox(x, y, w, 208.0, "DataTable");
    let columns: Vec<String> = ["Component", "Module", "Status"].iter().map(|s| s.to_string()).collect();
    let rows: Vec<Vec<String>> = vec![
        vec!["Button".into(), "buttons".into(), "stable".into()],
        vec!["Slider".into(), "selection".into(), "stable".into()],
        vec!["Card".into(), "containers".into(), "stable".into()],
    ];
    DataTable(columns.as_slice(), rows.as_slice(), x + 16.0, y + 44.0, ((w - 44.0) / 3.0).max(96.0));

    groupBox(x, y + 224.0, w, 184.0, "DescriptionList");
    let pairs: Vec<(String, String)> = vec![
        ("Crate".into(), "rustmp-material3".into()),
        ("Widgets".into(), "90+ composables".into()),
        ("Backend".into(), "valo + wgpu".into()),
    ];
    DescriptionList(pairs.as_slice(), x + 16.0, y + 268.0, w - 32.0);
}

pub(crate) fn page_charts(_env: &PageEnv, rect: DockRect) {
    let (x, y, w, _h) = rect;
    let scheme = currentColorScheme();
    let half = ((w - 48.0) / 2.0).max(160.0);
    let gap = 16.0;
    let right = x + 32.0 + half + gap;
    let quarters = ["Q1", "Q2", "Q3", "Q4"].iter().map(|s| s.to_string()).collect::<Vec<_>>();
    let series = || ChartData::series(vec![
        ChartSeries::of("线上", vec![(0.0, 3.0), (1.0, 7.0), (2.0, 5.0), (3.0, 9.0)]),
        ChartSeries::of("线下", vec![(0.0, 2.0), (1.0, 4.0), (2.0, 6.0), (3.0, 3.0)]),
    ]);
    let opts = |title: &str| {
        ChartOptions::default()
            .title(title)
            .legend(false)
            .height(180.0)
            .xLabels(quarters.clone())
    };

    groupBox(x, y, w, 240.0, "折线 / 面积 / 平滑 / 阶梯");
    Chart(ChartType::Line, series(), opts("Line"), x + 16.0, y + 44.0, half, 180.0);
    Chart(ChartType::Area, series(), opts("Area"), right, y + 44.0, half, 180.0);

    groupBox(x, y + 252.0, w, 240.0, "柱状 / 堆叠 / 分组 / 区间");
    Chart(ChartType::GroupedBar, series(), opts("Grouped"), x + 16.0, y + 296.0, half, 180.0);
    Chart(
        ChartType::StackedBar,
        series(),
        opts("Stacked").dataLabels(true),
        right,
        y + 296.0,
        half,
        180.0,
    );

    groupBox(x, y + 504.0, w, 240.0, "饼图 / 环形图 / 漏斗图");
    let pie = || ChartData::pie(vec![
        PieSlice::new("桌面", 45.0, [0.0; 4]),
        PieSlice::new("移动", 30.0, [0.0; 4]),
        PieSlice::new("平板", 25.0, [0.0; 4]),
    ]);
    Chart(ChartType::Pie, pie(), ChartOptions::default().title("Pie").height(180.0), x + 16.0, y + 548.0, half, 180.0);
    Chart(ChartType::Donut, pie(), ChartOptions::default().title("Donut").height(180.0), right, y + 548.0, half, 180.0);

    groupBox(x, y + 756.0, w, 240.0, "散点 / 气泡 / 直方图");
    let xy = || ChartData::series(vec![ChartSeries::of("样本", vec![
        (1.0, 2.0), (2.0, 5.0), (3.0, 3.0), (4.0, 8.0), (5.0, 6.0),
    ])]);
    Chart(ChartType::Scatter, xy(), ChartOptions::default().title("Scatter").legend(false).height(180.0), x + 16.0, y + 800.0, half, 180.0);
    Chart(
        ChartType::Bubble,
        ChartData::series(vec![ChartSeries {
            label: "气泡".into(),
            color: [0.0; 4],
            points: vec![
                DataPoint::bubble(1.0, 2.0, 1.0),
                DataPoint::bubble(2.0, 5.0, 2.5),
                DataPoint::bubble(3.0, 3.0, 0.8),
                DataPoint::bubble(4.0, 8.0, 3.6),
            ],
        }]),
        ChartOptions::default().title("Bubble").legend(false).height(180.0),
        right,
        y + 800.0,
        half,
        180.0,
    );

    groupBox(x, y + 1008.0, w, 240.0, "雷达 / 径向柱 / K 线");
    let radarData = ChartData::series(vec![ChartSeries::of("能力", vec![
        (0.0, 8.0), (1.0, 6.0), (2.0, 9.0), (3.0, 5.0), (4.0, 7.0), (5.0, 8.0),
    ])]);
    Chart(
        ChartType::Radar,
        radarData,
        ChartOptions::default().title("Radar").legend(false).height(180.0).xLabels(
            ["A", "B", "C", "D", "E", "F"].iter().map(|s| s.to_string()).collect(),
        ),
        x + 16.0,
        y + 1052.0,
        half,
        180.0,
    );
    Chart(
        ChartType::RadialBar,
        ChartData::series(vec![ChartSeries::of("进度", vec![
            (0.0, 8.0), (1.0, 5.0), (2.0, 7.0), (3.0, 9.0),
        ])]),
        ChartOptions::default().title("Radial").legend(false).height(180.0),
        right,
        y + 1052.0,
        half,
        180.0,
    );

    groupBox(x, y + 1260.0, w, 240.0, "瀑布 / 桑基 / K 线细部");
    Chart(
        ChartType::Waterfall,
        ChartData::waterfall(vec![
            WaterfallEntry::new("起始", 10.0, WaterfallKind::Total),
            WaterfallEntry::new("收入", 6.0, WaterfallKind::Increase),
            WaterfallEntry::new("支出", -4.0, WaterfallKind::Decrease),
            WaterfallEntry::new("结余", 12.0, WaterfallKind::Total),
        ]),
        ChartOptions::default().title("Waterfall").legend(false).height(180.0),
        x + 16.0,
        y + 1304.0,
        half,
        180.0,
    );
    Chart(
        ChartType::Sankey,
        ChartData::sankey(
            vec![
                SankeyNode::new("入口", 10.0),
                SankeyNode::new("处理", 6.0),
                SankeyNode::new("归档", 4.0),
                SankeyNode::new("出口", 10.0),
            ],
            vec![
                SankeyLink::new(0, 1, 6.0),
                SankeyLink::new(0, 2, 4.0),
                SankeyLink::new(1, 3, 6.0),
                SankeyLink::new(2, 3, 4.0),
            ],
        ),
        ChartOptions::default().title("Sankey").legend(false).height(180.0),
        right,
        y + 1304.0,
        half,
        180.0,
    );

    groupBox(x, y + 1512.0, w, 220.0, "兼容控件：BarChart / Stepper");
    let values: Vec<f32> = vec![0.6, 0.9, 0.4, 0.75, 0.5, 0.85];
    BarChart(values.as_slice(), quarters.as_slice(), x + 16.0, y + 1556.0, w - 32.0, 96.0);
    let steps: Vec<String> = ["Create", "Configure", "Preview", "Ship"].iter().map(|s| s.to_string()).collect();
    Stepper(steps.as_slice(), 1, x + 16.0, y + 1656.0, w - 32.0);
    drawText(&tr("21 种图型共用 ChartData / ChartOptions / Scale 数据模型"), x + 16.0, y + 1706.0, 12.0, scheme.onSurfaceVariant);
}

// ══════════════════════════ DiffView / Markdown ══════════════════════════

pub(crate) fn page_diff_view(env: &PageEnv, rect: DockRect) {
    let (x, y, w, _h) = rect;
    let scheme = currentColorScheme();
    let lines = [
        ("- old config", scheme.errorContainer),
        ("+ new config", scheme.primaryContainer),
        ("  build workspace", scheme.surfaceContainerLow),
        ("+ enable wasm target", scheme.primaryContainer),
        ("  cargo test --workspace", scheme.surfaceContainerLow),
    ]
    .iter()
    .map(|(text, color)| DiffLine::new(*text, *color))
    .collect::<Vec<_>>();
    groupBox(x, y, w, 208.0, "DiffView");
    let counter = env.actionCount;
    let on_click = std::rc::Rc::new(move || counter.set(counter.get().wrapping_add(1)));
    rustmp_call!(DiffView, lines.as_slice(), on_click, x + 16.0, y + 50.0, w - 32.0);
}

pub(crate) fn page_markdown(_env: &PageEnv, rect: DockRect) {
    let (x, y, w, _h) = rect;
    groupBox(x, y, w, 244.0, "Markdown");
    let blocks = vec![
        MarkdownBlock::title("rustmp Story"),
        MarkdownBlock::heading("Quick start"),
        MarkdownBlock::bullet("Compose functions use PascalCase"),
        MarkdownBlock::bullet("State fields use lowerCamelCase"),
        MarkdownBlock::code("cargo run -p examples --example story"),
    ];
    rustmp_call!(Markdown, blocks.as_slice(), x, y, w);
}

// ══════════════════════════ Calendar / Chat ══════════════════════════

#[composable]
pub(crate) fn page_calendar(env: &PageEnv, rect: DockRect) {
    let tabChoice = remember(|| mutableStateOf(0_usize));
    let (x, y, w, _h) = rect;
    groupBox(x, y, w, 288.0, "Calendar");
    let state = CalendarState::from_state(tabChoice);
    rustmp_call!(Calendar, state, x, y, w);
}

pub(crate) fn page_chat(env: &PageEnv, rect: DockRect) {
    let (x, y, w, _h) = rect;
    let messages = [
        (true, "Hello from rustmp"),
        (false, "Hi! Does this work on wasm?"),
        (true, "Yes — platform events are abstracted"),
        (false, "Nice, ship it"),
    ]
    .iter()
    .map(|(mine, text)| ChatMessage::new(*mine, *text))
    .collect::<Vec<_>>();
    groupBox(x, y, w, 248.0, "Chat");
    let counter = env.actionCount;
    let on_bubble = std::rc::Rc::new(move |_index: usize| counter.set(counter.get().wrapping_add(1)));
    rustmp_call!(Chat, messages.as_slice(), on_bubble, x + 24.0, y + 50.0, w - 48.0);
}
