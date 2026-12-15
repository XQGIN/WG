//! 通用组件库。
//!
//! 所有组件都遵循同一套约定：
//!
//! - 颜色、间距、圆角、字号一律从 [`Theme`] 取，不在组件里写死数值；
//! - 交互回调统一是 GPUI 的 `Fn(&E, &mut Window, &mut App)`，由调用方用
//!   `cx.listener(...)` 或闭包把状态写回；
//! - 需要状态（悬停/按下/焦点）的元素必须带 `id`，否则 GPUI 无法追踪交互状态。
//!
//! 组件只负责「长什么样、什么时候算被点了」，不含任何业务逻辑。

pub mod button;
pub mod chip;
pub mod feedback;
pub mod input;
pub mod select;
pub mod slider;
pub mod toggle;

pub use button::{Button, ButtonKind, ButtonSize};
pub use chip::{chip, radio_chip};
pub use feedback::badge;
pub use input::TextInput;
pub use toggle::switch;
