pub mod d3d12x;
pub mod kernel_xbox;
pub mod xgameruntime;

use crate::HleModule;

pub fn all() -> Vec<HleModule> {
    vec![
        xgameruntime::module(),
        kernel_xbox::module(),
        d3d12x::module(),
    ]
}
