//! 无窗口 story 宿主：Android/iOS/OHOS 原生壳接入前的 AppRoot 烟雾测试。
//! 桌面调试也可直接 `cargo run -p examples --bin story-headless`。

use rustmp::animation::driver::animationFrame;
use rustmp::platform::PlatformHost;

fn main() {
    let mut host = PlatformHost::new();
    let stats = examples::platform_story::attachStory(&mut host);
    for frame in 0..3 {
        host.frame(|| animationFrame(frame * 16_000_000));
    }
    println!(
        "story-headless ok page={} actions={}",
        stats.page.get(),
        stats.actionCount.get()
    );
}
