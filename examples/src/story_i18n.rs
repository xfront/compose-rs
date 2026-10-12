//! Story 的轻量 i18n：源码里的英文/简中原文作为 key，映射到简中 / 繁中 / 韩文。
//!
//! `tr()` 读取运行时全局语言状态并登记重组依赖；未收录的文案原样返回，
//! 方便渐进式覆盖。语言切换走 `setLocale()` / `nextLocale()`，所有调用点共用。

use rustmp::runtime::prelude::{localeState, Locale};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Entry {
    source: &'static str,
    zh_cn: &'static str,
    zh_tw: &'static str,
    ko: &'static str,
}

const fn entry(source: &'static str, zh_cn: &'static str, zh_tw: &'static str, ko: &'static str) -> Entry {
    Entry { source, zh_cn, zh_tw, ko }
}

/// 文案表：source → (简体中文, 繁体中文, 韩文)。
const ENTRIES: &[Entry] = &[
    // ── 外壳 / 菜单 / 状态栏 / 停靠面板 ──
    entry("Story — Compose Showcase", "Story — Compose 展示", "Story — Compose 展示", "Story — Compose 쇼케이스"),
    entry("Jetpack Compose architecture · GPU accelerated", "Jetpack Compose 架构 · GPU 加速", "Jetpack Compose 架構 · GPU 加速", "Jetpack Compose 아키텍처 · GPU 가속"),
    entry("File", "文件", "檔案", "파일"),
    entry("View", "视图", "檢視", "보기"),
    entry("Theme", "主题", "主題", "테마"),
    entry("Help", "帮助", "說明", "도움말"),
    entry("Language", "语言", "語言", "언어"),
    entry("New window", "新建窗口", "新增視窗", "새 창"),
    entry("Modal dialog", "模态对话框", "強制回應對話框", "모달 대화상자"),
    entry("Exit", "退出", "結束", "종료"),
    entry("Reset window layout", "重置窗口布局", "重設視窗配置", "창 레이아웃 초기화"),
    entry("重置窗口布局", "重置窗口布局", "重設視窗配置", "창 레이아웃 초기화"),
    entry("Violet", "紫罗兰", "紫羅蘭", "바이올렛"),
    entry("Forest", "森林", "森林", "포레스트"),
    entry("Ocean", "海洋", "海洋", "오션"),
    entry("Amber", "琥珀", "琥珀", "앰버"),
    entry("Rose", "玫瑰", "玫瑰", "로즈"),
    entry("Palette: ", "配色：", "配色：", "팔레트: "),
    entry("Light theme", "浅色主题", "淺色主題", "라이트 테마"),
    entry("Dark theme", "深色主题", "深色主題", "다크 테마"),
    entry("Liquid glass", "液态玻璃", "液態玻璃", "리퀴드 글래스"),
    entry("About rustmp", "关于 rustmp", "關於 rustmp", "rustmp 정보"),
    entry("Second system window", "第二个系统窗口", "第二個系統視窗", "두 번째 시스템 창"),
    entry("Shares one ComposeContext + runtime with the main window.", "与主窗口共享同一 ComposeContext 和运行时。", "與主視窗共用同一 ComposeContext 與執行時期。", "주 창과 ComposeContext 및 런타임을 공유합니다."),
    entry("Non-modal: the parent window keeps receiving input.", "非模态：父窗口仍可接收输入。", "非強制回應：父視窗仍可接收輸入。", "비모달: 부모 창도 입력을 계속 받습니다."),
    entry("Modal dialog (system window)", "模态对话框（系统窗口）", "強制回應對話框（系統視窗）", "모달 대화상자(시스템 창)"),
    entry("Press Esc or click Close.", "按 Esc 或点击“关闭”。", "按 Esc 或點擊「關閉」。", "Esc를 누르거나 닫기를 클릭하세요."),
    entry("The parent window is blocked while this window is open.", "此窗口打开期间父窗口不可用。", "此視窗開啟期間父視窗不可用。", "이 창이 열려 있는 동안 부모 창은 차단됩니다."),
    entry("Close", "关闭", "關閉", "닫기"),
    entry("解决方案资源管理器", "解决方案资源管理器", "方案總管", "솔루션 탐색기"),
    entry("工具箱", "工具箱", "工具箱", "도구 상자"),
    entry("文档", "文档", "文件", "문서"),
    entry("输出", "输出", "輸出", "출력"),
    entry("错误列表", "错误列表", "錯誤清單", "오류 목록"),
    entry("属性", "属性", "屬性", "속성"),
    entry("pages", "页", "頁", "페이지"),
    entry("page", "页", "頁", "페이지"),
    entry("docking workspace", "停靠工作区", "停靠工作區", "도킹 작업 영역"),
    entry("clicks", "点击", "點擊", "클릭"),
    entry("页面: ", "页面: ", "頁面: ", "페이지: "),
    entry("分组: ", "分组: ", "分組: ", "그룹: "),
    entry("✓ 0 个错误 · 0 个警告 · 0 条消息", "✓ 0 个错误 · 0 个警告 · 0 条消息", "✓ 0 個錯誤 · 0 個警告 · 0 則訊息", "✓ 오류 0개 · 경고 0개 · 메시지 0개"),

    // ── Ribbon ──
    entry("Home", "开始", "首頁", "홈"),
    entry("Insert", "插入", "插入", "삽입"),
    entry("Appearance", "外观", "外觀", "모양"),
    entry("Clipboard", "剪贴板", "剪貼簿", "클립보드"),
    entry("Font", "字体", "字型", "글꼴"),
    entry("Paragraph", "段落", "段落", "단락"),
    entry("Tables", "表格", "表格", "표"),
    entry("Illustrations", "插图", "插圖", "일러스트"),
    entry("Links", "链接", "連結", "링크"),
    entry("Window", "窗口", "視窗", "창"),
    entry("Palette", "配色", "配色", "팔레트"),
    entry("Effects", "效果", "效果", "효과"),
    entry("Paste", "粘贴", "貼上", "붙여넣기"),
    entry("Cut", "剪切", "剪下", "잘라내기"),
    entry("Copy", "复制", "複製", "복사"),
    entry("Format", "格式", "格式", "서식"),
    entry("Bold", "粗体", "粗體", "굵게"),
    entry("Italic", "斜体", "斜體", "기울임꼴"),
    entry("Underline", "下划线", "底線", "밑줄"),
    entry("Align", "对齐", "對齊", "정렬"),
    entry("Bullets", "项目符号", "項目符號", "글머리 기호"),
    entry("Numbers", "编号", "編號", "번호 매기기"),
    entry("Indent", "缩进", "縮排", "들여쓰기"),
    entry("Chart", "图表", "圖表", "차트"),
    entry("Picture", "图片", "圖片", "그림"),
    entry("Shapes", "形状", "圖形", "도형"),
    entry("Icons", "图标", "圖示", "아이콘"),
    entry("Link", "链接", "連結", "링크"),
    entry("Bookmark", "书签", "書籤", "북마크"),
    entry("Charts", "图表", "圖表", "차트"),
    entry("Lists", "列表", "清單", "목록"),
    entry("Video", "视频", "影片", "비디오"),
    entry("Modal", "模态", "強制回應", "모달"),
    entry("Light", "浅色", "淺色", "라이트"),
    entry("Dark", "深色", "深色", "다크"),
    entry("Reset", "重置", "重設", "초기화"),
    entry("简体中文", "简体中文", "簡體中文", "간체 중국어"),
    entry("繁體中文", "繁體中文", "繁體中文", "번체 중국어"),
    entry("한국어", "韩文", "韓文", "한국어"),
    entry("English", "英文", "英文", "영어"),

    // ── 页面分组 / 标题 ──
    entry("概览", "概览", "概覽", "개요"),
    entry("Basics", "基础", "基礎", "기본"),
    entry("Containers", "容器", "容器", "컨테이너"),
    entry("Navigation", "导航", "導覽", "탐색"),
    entry("Feedback", "反馈", "回饋", "피드백"),
    entry("Data", "数据", "資料", "데이터"),
    entry("Platform", "平台", "平台", "플랫폼"),
    entry("Overview", "概览", "概覽", "개요"),
    entry("Buttons", "按钮", "按鈕", "버튼"),
    entry("Toggles", "开关", "切換", "토글"),
    entry("Slider & Progress", "滑杆与进度", "滑桿與進度", "슬라이더 및 진행률"),
    entry("Text Field", "文本框", "文字欄位", "텍스트 필드"),
    entry("Chips", "芯片", "晶片", "칩"),
    entry("Buttons Plus", "增强按钮", "進階按鈕", "고급 버튼"),
    entry("Typography", "排版", "字體排版", "타이포그래피"),
    entry("Indicators", "指示器", "指標", "인디케이터"),
    entry("Cards & Panels", "卡片与面板", "卡片與面板", "카드 및 패널"),
    entry("Surfaces & Groups", "表面与分组", "表面與群組", "표면 및 그룹"),
    entry("Tabs", "标签页", "索引標籤", "탭"),
    entry("Rail & Drawer", "导航栏与抽屉", "導覽列與抽屜", "레일 및 서랍"),
    entry("Accordion & More", "手风琴等", "手風琴與更多", "아코디언 등"),
    entry("App Bars", "应用栏", "應用程式列", "앱 바"),
    entry("Tooltip & Skeleton", "提示与骨架", "工具提示與骨架", "툴팁 및 스켈레톤"),
    entry("Dialogs & Alerts", "对话框与警报", "對話框與警示", "대화상자 및 알림"),
    entry("Overlays", "浮层", "覆蓋層", "오버레이"),
    entry("Charts & Stepper", "图表与步进器", "圖表與步驟指示器", "차트 및 스테퍼"),
    entry("Navigation 3", "导航 3", "導覽 3", "탐색 3"),
    entry("Windows & Modal", "窗口与模态", "視窗與強制回應", "창 및 모달"),
    entry("Showcase", "扩展展示", "擴充展示", "쇼케이스"),
    entry("Widgets Plus", "扩展控件", "擴充控制項", "확장 위젯"),
    entry("Interactive Extras", "交互扩展", "互動擴充", "인터랙티브 확장"),
    entry("Material 2", "Material 2 形态", "Material 2 形態", "Material 2 형태"),

    // ── 页面说明 ──
    entry("rustmp story：整窗 VS2022 停靠工作区，左侧导航、中间文档、外围工具面板。", "rustmp story：整窗 VS2022 停靠工作区，左侧导航、中间文档、外围工具面板。", "rustmp story：整窗 VS2022 停靠工作區，左側導覽、中間文件、外圍工具面板。", "rustmp story: 전체 창 VS2022 도킹 작업 영역, 왼쪽 탐색, 가운데 문서, 주변 도구 패널."),
    entry("Filled / Outlined / Text / Icon / FAB / Toggle 与各交互态。", "Filled / Outlined / Text / Icon / FAB / Toggle 与各交互态。", "Filled / Outlined / Text / Icon / FAB / Toggle 與各交互態。", "Filled / Outlined / Text / Icon / FAB / Toggle 및 각 상호작용 상태."),
    entry("Checkbox / TriState / Radio / Switch 的选择语义。", "Checkbox / TriState / Radio / Switch 的选择语义。", "Checkbox / TriState / Radio / Switch 的選擇語意。", "Checkbox / TriState / Radio / Switch 선택 의미."),
    entry("滑杆数值输入与线性 / 圆形进度指示。", "滑杆数值输入与线性 / 圆形进度指示。", "滑桿數值輸入與線性 / 圓形進度指示。", "슬라이더 값 입력 및 선형 / 원형 진행 표시."),
    entry("输入框外观：SearchBar / 占位符 / 带值文本域。", "输入框外观：SearchBar / 占位符 / 带值文本域。", "輸入框外觀：SearchBar / 佔位符 / 有值文字欄位。", "입력창 모양: SearchBar / 자리표시자 / 값이 있는 텍스트 필드."),
    entry("Assist / Filter / Input 芯片与头像。", "Assist / Filter / Input 芯片与头像。", "Assist / Filter / Input 晶片與頭像。", "Assist / Filter / Input 칩 및 아바타."),
    entry("Elevated / Tonal / Extended FAB / 自定义颜色与内容。", "Elevated / Tonal / Extended FAB / 自定义颜色与内容。", "Elevated / Tonal / Extended FAB / 自訂顏色與內容。", "Elevated / Tonal / Extended FAB / 사용자 지정 색상 및 콘텐츠."),
    entry("Material 3 字号缩放（display → label）。", "Material 3 字号缩放（display → label）。", "Material 3 字級縮放（display → label）。", "Material 3 글자 크기 배율(display → label)."),
    entry("StatusDot / Kbd / Link / VerticalDivider。", "StatusDot / Kbd / Link / VerticalDivider。", "StatusDot / Kbd / Link / VerticalDivider。", "StatusDot / Kbd / Link / VerticalDivider."),
    entry("Card 三变体 / Panel / Divider / Badge。", "Card 三变体 / Panel / Divider / Badge。", "Card 三種變體 / Panel / Divider / Badge。", "Card 3가지 변형 / Panel / Divider / Badge."),
    entry("Surface / GroupBox / 占位图 / 头像组。", "Surface / GroupBox / 占位图 / 头像组。", "Surface / GroupBox / 佔位圖 / 頭像群組。", "Surface / GroupBox / 자리표시 이미지 / 아바타 그룹."),
    entry("TabRow / Tabs 标签切换。", "TabRow / Tabs 标签切换。", "TabRow / Tabs 標籤切換。", "TabRow / Tabs 탭 전환."),
    entry("NavigationRail / NavigationDrawer 侧边导航。", "NavigationRail / NavigationDrawer 侧边导航。", "NavigationRail / NavigationDrawer 側邊導覽。", "NavigationRail / NavigationDrawer 측면 탐색."),
    entry("Accordion / Breadcrumb / Pagination 组合。", "Accordion / Breadcrumb / Pagination 组合。", "Accordion / Breadcrumb / Pagination 組合。", "Accordion / Breadcrumb / Pagination 조합."),
    entry("TopAppBar / BottomAppBar / NavigationBar / StatusBar。", "TopAppBar / BottomAppBar / NavigationBar / StatusBar。", "TopAppBar / BottomAppBar / NavigationBar / StatusBar。", "TopAppBar / BottomAppBar / NavigationBar / StatusBar."),
    entry("Tooltip / Skeleton / SkeletonText / EmptyState。", "Tooltip / Skeleton / SkeletonText / EmptyState。", "Tooltip / Skeleton / SkeletonText / EmptyState。", "Tooltip / Skeleton / SkeletonText / EmptyState."),
    entry("AlertDialog / Popover / InlineAlert / Banner。", "AlertDialog / Popover / InlineAlert / Banner。", "AlertDialog / Popover / InlineAlert / Banner。", "AlertDialog / Popover / InlineAlert / Banner."),
    entry("Notification / NotificationStack / Snackbar / BottomSheet。", "Notification / NotificationStack / Snackbar / BottomSheet。", "Notification / NotificationStack / Snackbar / BottomSheet。", "Notification / NotificationStack / Snackbar / BottomSheet."),
    entry("List / ListCustom / ListItem / GridView / TreeView。", "List / ListCustom / ListItem / GridView / TreeView。", "List / ListCustom / ListItem / GridView / TreeView。", "List / ListCustom / ListItem / GridView / TreeView."),
    entry("DataTable 与 DescriptionList。", "DataTable 与 DescriptionList。", "DataTable 與 DescriptionList。", "DataTable 및 DescriptionList."),
    entry("21 种图型共用 ChartData / ChartOptions / Scale，含 Stepper。", "21 种图型共用 ChartData / ChartOptions / Scale，含 Stepper。", "21 種圖型共用 ChartData / ChartOptions / Scale，含 Stepper。", "21가지 차트 유형이 ChartData / ChartOptions / Scale을 공유하며 Stepper 포함."),
    entry("Mock 后端渐变演示源 + 自动隐藏播放控件。", "Mock 后端渐变演示源 + 自动隐藏播放控件。", "Mock 後端漸層示範來源 + 自動隱藏播放控制項。", "Mock 백엔드 그라데이션 데모 소스 + 재생 컨트롤 자동 숨김."),
    entry("NavDisplay 回退栈 + 转场 + 内联对话框叠层。", "NavDisplay 回退栈 + 转场 + 内联对话框叠层。", "NavDisplay 返回堆疊 + 轉場 + 內嵌對話框疊層。", "NavDisplay 백스택 + 전환 + 인라인 대화상자 오버레이."),
    entry("多系统窗口与模态对话框（点按钮触发）。", "多系统窗口与模态对话框（点按钮触发）。", "多系統視窗與強制回應對話框（點按鈕觸發）。", "여러 시스템 창 및 모달 대화상자(버튼을 눌러 실행)."),
    entry("外壳结构：顶栏（标题 / 菜单 / ribbon）→ 停靠工作区 → 状态栏。左侧「解决方案资源管理器」列出全部页面，点击即切换中间「文档」面板。", "外壳结构：顶栏（标题 / 菜单 / ribbon）→ 停靠工作区 → 状态栏。左侧「解决方案资源管理器」列出全部页面，点击即切换中间「文档」面板。", "外殼結構：頂欄（標題 / 選單 / ribbon）→ 停靠工作區 → 狀態列。左側「方案總管」列出全部頁面，點擊即切換中間「文件」面板。", "셸 구조: 상단 표시줄(제목/메뉴/ribbon) → 도킹 작업 영역 → 상태 표시줄. 왼쪽 솔루션 탐색기가 모든 페이지를 나열하며 클릭하면 가운데 문서 패널이 전환됩니다."),
    entry("试试：点侧栏条目切页 · 拖标签头停靠 · 双击标签最大化 · 右键标签打开菜单。", "试试：点侧栏条目切页 · 拖标签头停靠 · 双击标签最大化 · 右键标签打开菜单。", "試試：點側欄條目切頁 · 拖標籤頭停靠 · 双击標籤最大化 · 右鍵標籤開啟選單。", "시도해 보세요: Sidebar 항목을 눌러 페이지 전환 · 탭 헤더를 끌어 도킹 · 탭 더블클릭으로 최대화 · 탭 우클릭으로 메뉴 열기."),
    entry("InkWell / SpinBox / RichText / CodeBlock / Settings / Spinner / Shimmer。", "InkWell / SpinBox / RichText / CodeBlock / Settings / Spinner / Shimmer。", "InkWell / SpinBox / RichText / CodeBlock / Settings / Spinner / Shimmer。", "InkWell / SpinBox / RichText / CodeBlock / Settings / Spinner / Shimmer."),
    entry("HoverCard / Carousel / PageIndicator / ExpansionTile / SearchableList。", "HoverCard / Carousel / PageIndicator / ExpansionTile / SearchableList。", "HoverCard / Carousel / PageIndicator / ExpansionTile / SearchableList。", "HoverCard / Carousel / PageIndicator / ExpansionTile / SearchableList."),
    entry("BottomNavigation / BadgedBox / DropdownMenu / SwipeToDismiss 等 M2 形态控件。", "BottomNavigation / BadgedBox / DropdownMenu / SwipeToDismiss 等 M2 形态控件。", "BottomNavigation / BadgedBox / DropdownMenu / SwipeToDismiss 等 M2 形態控制項。", "BottomNavigation / BadgedBox / DropdownMenu / SwipeToDismiss 등 M2 형태 위젯."),
    entry("点箭头或圆点翻页", "点箭头或圆点翻页", "點箭頭或圓點翻頁", "화살표나 점을 눌러 페이지 이동"),

    // ── 常见控件示例文案 ──
    entry("Save", "保存", "儲存", "저장"),
    entry("Export", "导出", "匯出", "내보내기"),
    entry("Share", "分享", "分享", "공유"),
    entry("Divider", "分隔线", "分隔線", "구분선"),
    entry("Surface", "表面", "表面", "표면"),
    entry("container + border + elevation", "容器 + 边框 + 阴影", "容器 + 框線 +  elevation", "컨테이너 + 테두리 + 고도"),
    entry("titled container", "带标题容器", "有標題容器", "제목이 있는 컨테이너"),
    entry("stacked avatars", "堆叠头像", "堆疊頭像", "겹친 아바타"),
    entry("Label", "标签", "標籤", "레이블"),
    entry("Placeholder text…", "占位文本…", "佔位文字…", "자리표시자 텍스트…"),
    entry("Custom content", "自定义内容", "自訂內容", "사용자 지정 콘텐츠"),
    entry("Hover target →", "悬停目标 →", "停留目標 →", "마우스 오버 대상 →"),
    entry("Popover content", "浮出内容", "快顯內容", "팝오버 콘텐츠"),
    entry("Rendered via a composable closure.", "由组合闭包渲染。", "由組合閉包轉譯。", "컴포저블 클로저로 렌더링됩니다."),
    entry("Copy link", "复制链接", "複製連結", "링크 복사"),
    entry("Send to device", "发送到设备", "傳送到裝置", "기기로 보내기"),
    entry("Delete", "删除", "刪除", "삭제"),
    entry("Confirm?", "确认？", "確認？", "확인하시겠습니까?"),
    entry("Press D to open a detail page.", "按 D 打开详情页。", "按 D 開啟詳細頁面。", "D 키를 눌러 상세 페이지를 엽니다."),
    entry("Press D for the next detail, Esc to go back.", "按 D 查看下一条详情，Esc 返回。", "按 D 查看下一筆詳情，Esc 返回。", "D 키로 다음 상세 정보, Esc 키로 뒤로 가기."),
    entry("Inline dialog overlay · Esc / scrim to dismiss.", "内联对话框浮层 · Esc / 点击遮罩关闭。", "內嵌對話框疊層 · Esc / 點擊遮罩關閉。", "인라인 대화상자 오버레이 · Esc / 배경 클릭으로 닫기."),
    entry("Shortcuts: N open extra · M open modal · Esc close.", "快捷键：N 新窗口 · M 模态 · Esc 关闭。", "快速鍵：N 新視窗 · M 強制回應 · Esc 關閉。", "단축키: N 새 창 · M 모달 · Esc 닫기."),
    entry("determinate", "确定进度", "確定進度", "확정 진행"),
    entry("indeterminate", "不确定进度", "不確定進度", "불확정 진행"),
    entry("Outline", "描边", "描邊", "윤곽"),
    entry("initial / glyph", "首字母 / 图标", "首字母 / 圖示", "이니셜 / 글리프"),
    entry("▸ TabRow shows an active indicator under the selected title.", "▸ TabRow 在选中标题下显示活动指示器。", "▸ TabRow 在選取標題下顯示活動指示器。", "▸ TabRow는 선택된 제목 아래 활성 표시기를 보여줍니다."),
    entry("▸ Tabs renders the pill/segment variant.", "▸ Tabs 渲染胶囊 / 分段变体。", "▸ Tabs 轉譯膠囊 / 區段變體。", "▸ Tabs는 알약/세그먼트 변형을 렌더링합니다."),
    entry("Expanded panel body drawn at the supplied content cursor.", "在给定内容游标处绘制展开面板主体。", "在給定內容游標處繪製展開面板主體。", "제공된 콘텐츠 커서에 확장된 패널 본문을 그립니다."),
    entry("Share “report.pdf”", "分享“report.pdf”", "分享「report.pdf」", "“report.pdf” 공유"),
    entry("GridView ▸ (widen panel to view)", "GridView ▸（加宽面板查看）", "GridView ▸（加寬面板檢視）", "GridView ▸(패널을 넓혀 보기)"),
    // ── Animation 演示页 ──
    entry("Animation", "动画", "動畫", "애니메이션"),
    entry("动画", "动画", "動畫", "애니메이션"),
    entry(
        "缓动、弹簧、曲线与隐式动画的实时演示。",
        "缓动、弹簧、曲线与隐式动画的实时演示。",
        "緩動、彈簧、曲線與隱式動畫的即時演示。",
        "이징, 스프링, 커브와 암시적 애니메이션 실시간 데모.",
    ),
    entry(
        "1 · Tween — one controller drives position + color + size",
        "1 · 补间 — 同一控制器驱动位置 + 颜色 + 尺寸",
        "1 · 補間 — 同一控制器驅動位置 + 顏色 + 尺寸",
        "1 · 트윈 — 하나의 컨트롤러가 위치·색상·크기 구동",
    ),
    entry(
        "2 · SpringSimulation — underdamped / critical / overdamped",
        "2 · 弹簧仿真 — 欠阻尼 / 临界 / 过阻尼",
        "2 · 彈簧模擬 — 欠阻尼 / 臨界 / 過阻尼",
        "2 · 스프링 시뮬레이션 — 저감쇠 / 임계 / 과감쇠",
    ),
    entry(
        "3 · CurvedAnimation — same controller, four different curves",
        "3 · 曲线动画 — 同一控制器，四种不同曲线",
        "3 · 曲線動畫 — 同一控制器，四種不同曲線",
        "3 · 커브 애니메이션 — 같은 컨트롤러, 서로 다른 네 가지 커브",
    ),
    entry(
        "4 · AnimatedValue — implicit animation (click to randomize)",
        "4 · 隐式动画 — 点击随机新目标，0.5s 缓动过去",
        "4 · 隱式動畫 — 點擊隨機新目標，0.5s 緩動過去",
        "4 · 암시적 애니메이션 — 클릭으로 무작위 목표 이동",
    ),
    entry("5 · Decay — fling inertia", "5 · 衰减 — 惯性滑动", "5 · 衰減 — 慣性滑動", "5 · 감쇠 — 플링 관성"),
    entry("Restart", "重启", "重啟", "다시 시작"),
    entry("Release Spring", "释放弹簧", "釋放彈簧", "스프링 놓기"),
    entry("Randomize Target", "随机目标", "隨機目標", "무작위 목표"),
    entry("Fling", "惯性滑动", "慣性滑動", "플링"),
    // ── Async 演示页 ──
    entry("Async", "异步", "非同步", "비동기"),
    entry(
        "异步任务的进度、加载态与完成提示。",
        "异步任务的进度、加载态与完成提示。",
        "非同步任務的進度、載入態與完成提示。",
        "비동기 작업의 진행률, 로딩 상태와 완료 표시.",
    ),
    entry(
        "Async · frame-driven simulation + real coroutines",
        "Async（帧驱动模拟 + 真实协程）",
        "Async（影格驅動模擬 + 真實協程）",
        "Async(프레임 구동 시뮬레이션 + 실제 코루틴)",
    ),
    entry("Run coroutine sleep(1.2s)", "启动协程 sleep(1.2s)", "啟動協程 sleep(1.2s)", "코루틴 sleep(1.2s) 실행"),
    entry("Coroutines done", "协程完成", "協程完成", "코루틴 완료"),
    entry("Workspace sync", "工作区同步", "工作區同步", "워크스페이스 동기화"),
    entry(
        "同步完成 · 1,284 条记录已更新",
        "同步完成 · 1,284 条记录已更新",
        "同步完成 · 1,284 條記錄已更新",
        "동기화 완료 · 1,284개 레코드 업데이트됨",
    ),
    entry("正在拉取远端变更…", "正在拉取远端变更…", "正在拉取遠端變更…", "원격 변경 사항을 가져오는 중…"),
    entry("等待开始 · 预计 1.2s", "等待开始 · 预计 1.2s", "等待開始 · 預計 1.2s", "시작 대기 중 · 약 1.2초"),
    entry("同步进度", "同步进度", "同步進度", "동기화 진행률"),
    entry("全部完成", "全部完成", "全部完成", "모두 완료"),
    entry("Connect to workspace", "连接工作区", "連接工作區", "워크스페이스 연결"),
    entry("Fetch remote records", "拉取远端记录", "拉取遠端記錄", "원격 레코드 가져오기"),
    entry("Merge local changes", "合并本地更改", "合併本地更改", "로컬 변경 병합"),
    entry("Write index", "写入索引", "寫入索引", "인덱스 쓰기"),
    entry("waiting", "等待中", "等待中", "대기 중"),
    entry("running", "进行中", "進行中", "실행 중"),
    entry("done", "完成", "完成", "완료"),
    entry("Run task", "运行任务", "執行任務", "작업 실행"),
    entry("Run again", "再次运行", "再次執行", "다시 실행"),
    // ── Animation 页（对齐 compose-rs 9 个演示）──
    entry("Start Tween", "开始补间", "開始補間", "트윈 시작"),
    entry("Start Curves", "开始曲线", "開始曲線", "커브 시작"),
    entry("Slow Fling", "慢速滑动", "慢速慣性", "느린 플링"),
    entry("Medium Fling", "中速滑动", "中速慣性", "중간 플링"),
    entry("Fast Fling", "快速滑动", "快速慣性", "빠른 플링"),
    entry(
        "6 · TweenSequence — multi-stage path (right→down←left↑up)",
        "6 · 补间序列 — 多阶段路径（右→下←左↑上）",
        "6 · 補間序列 — 多階段路徑（右→下←左↑上）",
        "6 · 트윈 시퀀스 — 다단계 경로(오른쪽→아래←왼쪽↑위)",
    ),
    entry("Start Sequence", "开始序列", "開始序列", "시퀀스 시작"),
    entry("Move Right", "右移", "右移", "오른쪽 이동"),
    entry("Move Down", "下移", "下移", "아래 이동"),
    entry("Move Left", "左移", "左移", "왼쪽 이동"),
    entry("Move Up", "上移", "上移", "위 이동"),
    entry(
        "7 · Interval + ReverseAnimation — staggered properties from one controller",
        "7 · 区间 + 反转动画 — 同一控制器上的交错属性",
        "7 · 區間 + 反轉動畫 — 同一控制器上的交錯屬性",
        "7 · 인터벌 + 리버스 애니메이션 — 하나의 컨트롤러로 교차 속성",
    ),
    entry("Start Staggered", "交错启动", "交錯啟動", "교차 시작"),
    entry("Opacity", "透明度", "透明度", "투명도"),
    entry("Scale", "缩放", "縮放", "크기"),
    entry("Slide", "滑动", "滑動", "슬라이드"),
    entry(
        "8 · Spring Presets — Default / Stiff / Bouncy / Smooth / Gentle",
        "8 · 弹簧预设 — Default / Stiff / Bouncy / Smooth / Gentle",
        "8 · 彈簧預設 — Default / Stiff / Bouncy / Smooth / Gentle",
        "8 · 스프링 프리셋 — Default / Stiff / Bouncy / Smooth / Gentle",
    ),
    entry("Release Springs", "释放弹簧组", "釋放彈簧組", "스프링 놓기"),
    entry(
        "9 · Easing Showcase — all 25 easing curves",
        "9 · 缓动全览 — 全部 25 条缓动曲线",
        "9 · 緩動全覽 — 全部 25 條緩動曲線",
        "9 · 이징 쇼케이스 — 25개 이징 커브 전체",
    ),
    entry("Start Easing", "开始缓动", "開始緩動", "이징 시작"),
];

/// 英文覆盖：英文原文直接回退 source，这里只列中文/韩文原文的英文说法。
const EN_OVERRIDES: &[(&str, &str)] = &[
    ("重置窗口布局", "Reset window layout"),
    ("解决方案资源管理器", "Solution Explorer"),
    ("工具箱", "Toolbox"),
    ("文档", "Document"),
    ("输出", "Output"),
    ("错误列表", "Error List"),
    ("属性", "Properties"),
    ("页面: ", "Page: "),
    ("分组: ", "Group: "),
    ("✓ 0 个错误 · 0 个警告 · 0 条消息", "✓ 0 errors · 0 warnings · 0 messages"),
    ("简体中文", "Simplified Chinese"),
    ("繁體中文", "Traditional Chinese"),
    ("한국어", "Korean"),
    ("概览", "Overview"),
    ("rustmp story：整窗 VS2022 停靠工作区，左侧导航、中间文档、外围工具面板。", "rustmp story: full-window VS2022 docking workspace with left navigation, center document, and surrounding tool panels."),
    ("Filled / Outlined / Text / Icon / FAB / Toggle 与各交互态。", "Filled / Outlined / Text / Icon / FAB / Toggle and their interaction states."),
    ("Checkbox / TriState / Radio / Switch 的选择语义。", "Selection semantics of Checkbox / TriState / Radio / Switch."),
    ("滑杆数值输入与线性 / 圆形进度指示。", "Slider value input and linear / circular progress indicators."),
    ("输入框外观：SearchBar / 占位符 / 带值文本域。", "Text field appearance: SearchBar / placeholder / filled text field."),
    ("Assist / Filter / Input 芯片与头像。", "Assist / Filter / Input chips and avatars."),
    ("Elevated / Tonal / Extended FAB / 自定义颜色与内容。", "Elevated / Tonal / Extended FAB / custom colors and content."),
    ("Material 3 字号缩放（display → label）。", "Material 3 type scale (display → label)."),
    ("Card 三变体 / Panel / Divider / Badge。", "Three Card variants / Panel / Divider / Badge."),
    ("Surface / GroupBox / 占位图 / 头像组。", "Surface / GroupBox / placeholder image / avatar group."),
    ("TabRow / Tabs 标签切换。", "TabRow / Tabs selection."),
    ("NavigationRail / NavigationDrawer 侧边导航。", "NavigationRail / NavigationDrawer side navigation."),
    ("Accordion / Breadcrumb / Pagination 组合。", "Accordion / Breadcrumb / Pagination composition."),
    ("DataTable 与 DescriptionList。", "DataTable and DescriptionList."),
    ("21 种图型共用 ChartData / ChartOptions / Scale，含 Stepper。", "21 chart types share ChartData / ChartOptions / Scale, plus Stepper."),
    ("Mock 后端渐变演示源 + 自动隐藏播放控件。", "Mock gradient backend demo source + auto-hiding playback controls."),
    ("NavDisplay 回退栈 + 转场 + 内联对话框叠层。", "NavDisplay back stack + transitions + inline dialog overlay."),
    ("多系统窗口与模态对话框（点按钮触发）。", "Multiple system windows and modal dialogs (triggered by buttons)."),
    ("外壳结构：顶栏（标题 / 菜单 / ribbon）→ 停靠工作区 → 状态栏。左侧「解决方案资源管理器」列出全部页面，点击即切换中间「文档」面板。", "Shell structure: title bar (title / menu / ribbon) → docking workspace → status bar. Solution Explorer on the left lists every page; click one to switch the center Document panel."),
    ("试试：点侧栏条目切页 · 拖标签头停靠 · 双击标签最大化 · 右键标签打开菜单。", "Try it: click a sidebar item to switch pages · drag a tab header to dock · double-click a tab to maximize · right-click a tab for its menu."),
    ("点箭头或圆点翻页", "Click an arrow or dot to change page"),
    ("InkWell / SpinBox / RichText / CodeBlock / Settings / Spinner / Shimmer。", "InkWell / SpinBox / RichText / CodeBlock / Settings / Spinner / Shimmer."),
    ("HoverCard / Carousel / PageIndicator / ExpansionTile / SearchableList。", "HoverCard / Carousel / PageIndicator / ExpansionTile / SearchableList."),
    ("BottomNavigation / BadgedBox / DropdownMenu / SwipeToDismiss 等 M2 形态控件。", "Material 2 style widgets: BottomNavigation / BadgedBox / DropdownMenu / SwipeToDismiss, and more."),
    ("动画", "Animation"),
    ("缓动、弹簧、曲线与隐式动画的实时演示。", "Live demos of easing, springs, curves and implicit animation."),
    ("异步任务的进度、加载态与完成提示。", "Progress, loading states and completion hints of async tasks."),
    ("同步完成 · 1,284 条记录已更新", "Sync complete · 1,284 records updated."),
    ("正在拉取远端变更…", "Fetching remote changes…"),
    ("等待开始 · 预计 1.2s", "Waiting to start · ~1.2s"),
    ("同步进度", "Sync progress"),
    ("全部完成", "All done"),
];

/// 无依赖的纯翻译（供测试与非组合上下文使用）。
pub fn translate(source: &str, locale: Locale) -> String {
    if locale == Locale::En {
        if let Some((_, english)) = EN_OVERRIDES.iter().find(|(key, _)| *key == source) {
            return (*english).to_string();
        }
        return source.to_string();
    }
    if let Some(item) = ENTRIES.iter().find(|item| item.source == source) {
        return match locale {
            Locale::ZhCn => item.zh_cn,
            Locale::ZhTw => item.zh_tw,
            Locale::Ko => item.ko,
            Locale::En => unreachable!(),
        }
        .to_string();
    }
    source.to_string()
}

/// 组合内翻译：读取全局语言状态并登记依赖，切换语言后自动重组。
pub fn tr(source: &str) -> String {
    translate(source, localeState().get())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn translates_all_four_locales() {
        assert_eq!(translate("File", Locale::ZhCn), "文件");
        assert_eq!(translate("File", Locale::ZhTw), "檔案");
        assert_eq!(translate("File", Locale::Ko), "파일");
        assert_eq!(translate("File", Locale::En), "File");
        assert_eq!(translate("概览", Locale::ZhTw), "概覽");
        assert_eq!(translate("概览", Locale::Ko), "개요");
        assert_eq!(translate("概览", Locale::En), "Overview");
        assert_eq!(translate("解决方案资源管理器", Locale::En), "Solution Explorer");
        assert_eq!(translate("简体中文", Locale::En), "Simplified Chinese");
        assert_eq!(translate("未收录文案", Locale::Ko), "未收录文案");
    }

    #[test]
    fn entries_are_unique_and_complete() {
        let mut sources = std::collections::HashSet::new();
        for item in ENTRIES {
            assert!(sources.insert(item.source), "重复 key: {}", item.source);
            assert!(!item.zh_cn.is_empty() && !item.zh_tw.is_empty() && !item.ko.is_empty());
        }
        assert!(ENTRIES.len() >= 150);

        let mut english = std::collections::HashSet::new();
        for (source, translated) in EN_OVERRIDES {
            assert!(english.insert(*source), "重复英文覆盖: {source}");
            assert!(!translated.is_empty());
        }
        for item in ENTRIES {
            let needs_override = item.zh_cn.chars().any(|ch| ch as u32 >= 0x4e00 && ch as u32 <= 0x9fff)
                && item.source.chars().any(|ch| ch as u32 >= 0x4e00 && ch as u32 <= 0x9fff);
            assert!(
                !needs_override || EN_OVERRIDES.iter().any(|(source, _)| *source == item.source),
                "中文原文缺少英文覆盖: {}",
                item.source
            );
        }
    }
}
