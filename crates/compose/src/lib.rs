//! The drawing side of the shell. Containers live in the system compositor, which animates
//! them on its own; what is inside them is painted with Direct2D only when it changes.
pub mod beacon;
pub mod effect;
pub mod gfx;
pub mod glass;
pub mod liquid_gpu;
pub mod painter;
pub mod parts;
pub mod play;
pub mod reading;
pub mod stage;
pub mod thumbs;
pub mod vector;

pub use gfx::{Gfx, Layer};
pub use glass::{Backdrop, Finish, Glass, GlassStyle, Liquid, Shape};
pub use liquid_gpu::LiquidGpu;
pub use painter::{Align, Bitmap, Painter, TextStyle};
pub use stage::Stage;
pub use thumbs::Thumbs;
