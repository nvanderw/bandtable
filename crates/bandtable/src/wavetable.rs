//! Band-limited wavetables: the harmonic series of sine, triangle, square and saw.
//!
//! **Two Nyquist limits, both tested** (docs/synth.md).
//!
//! - *Output:* for a note at frequency `f`, the table used holds only harmonics `h` with
//!   `h·f ≤ sr/2`, so nothing above the output Nyquist frequency is generated. A note at or above
//!   `sr/2` is silent.
//! - *Table:* a table of `N` samples can represent at most `N/2` harmonics, and linear
//!   interpolation (a triangle kernel, frequency response sinc²) leaves images of harmonic `h` at
//!   `k·N ± h`, attenuated by about `(h/N)²`. At `h = N/8` there are 8 samples per cycle and the
//!   images are about 36 dB below it. So no table holds a harmonic above `N/8` = 512.
//!
//! **Summation kernels** (plans/archive/player.md, P.13) choose how much of each harmonic a table keeps;
//! see [`Kernel`]. Every kernel obeys both limits, and keeps the fundamental at weight 1.
//!
//! **Equal loudness** (plans/archive/synth-polish.md, P.3): every table has a gain that brings it to the
//! loudness of the sine at the notes it serves, by ISO 532-1, and never past a peak of 1; a note reads
//! its shape's gain at its own pitch (docs/synth.md).
//!
//! There are 28 tables per shape, with highest harmonics spaced in thirds of an octave from 1 to
//! 512. Indexing tables by *highest* harmonic rather than harmonic count keeps odd-harmonic shapes
//! (triangle, square) strictly below Nyquist as well.

mod builder;
mod families;
mod kernel;
mod leveling;
mod levels;
mod loudness;
mod synthesis;
mod table_set;
mod tables;

pub(crate) use builder::TableBuilder;
pub use families::WaveFamily;
pub use kernel::Kernel;
pub(crate) use leveling::WAVETABLE_MAKE_UP_DB;
pub(crate) use levels::{Level, MIDDLE_C_HZ};
pub(crate) use table_set::{Fade, TableSet};
pub use tables::{MAX_HARMONIC, Shape, TABLE_COUNT, TABLE_SIZE, Wavetables};
