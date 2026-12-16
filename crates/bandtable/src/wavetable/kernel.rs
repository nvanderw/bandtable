//! Summation kernels: how much of each harmonic a wavetable keeps (plans/archive/player.md, P.13).
//!
//! A table cut off at its highest harmonic `M` is the ideal waveform convolved with the Dirichlet
//! kernel, which overshoots a jump by about 9 % (the Gibbs phenomenon). A summation kernel
//! instead weights harmonic `h` by `w(h)`. With `L = M + 1` and `x = h/L`, every tapering kernel
//! reaches 0 at the first harmonic the table leaves out, so the cut is gradual.
//!
//! **Normalization.** Each weight is divided by `w(1)`, so the fundamental keeps its Dirichlet
//! level in every table (docs/synth.md). A sine is then identical under every kernel, a table
//! whose highest harmonic is 1 is a sine under every kernel (scaled by its shape's peak rule,
//! which depends on the kernel), and high notes do not lose 3 to 6 dB.

use core::f64::consts::PI;

/// A summation kernel: the weights of the harmonics of a truncated Fourier sum.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Kernel {
    /// Every harmonic at full weight: the plain truncated sum, with its Gibbs ripple. Today's
    /// sound, and the default.
    #[default]
    Dirichlet,
    /// Fejér's kernel, the Cesàro mean of the partial sums: a positive kernel, so the sum never
    /// leaves the range of the ideal waveform.
    Fejer,
    /// Lanczos's σ factors, a sinc taper.
    Lanczos,
    /// A raised cosine (Hann) taper.
    RaisedCosine,
    /// Jackson's kernel, the best positive kernel of its degree: no overshoot, and a sharper cut
    /// than Fejér's.
    Jackson,
    /// A Gaussian taper, truncated at `L`.
    Gaussian,
}

impl Kernel {
    /// Every kernel, in the order of the menu and of the C ABI.
    pub const ALL: [Self; 6] = [
        Self::Dirichlet,
        Self::Fejer,
        Self::Lanczos,
        Self::RaisedCosine,
        Self::Jackson,
        Self::Gaussian,
    ];

    /// The position in [`Kernel::ALL`], which is the kernel's number in the C ABI.
    #[must_use]
    pub const fn index(self) -> u32 {
        match self {
            Self::Dirichlet => 0,
            Self::Fejer => 1,
            Self::Lanczos => 2,
            Self::RaisedCosine => 3,
            Self::Jackson => 4,
            Self::Gaussian => 5,
        }
    }

    /// The kernel with this number, or `None`.
    #[must_use]
    pub fn from_index(index: u32) -> Option<Self> {
        Self::ALL.into_iter().find(|kernel| kernel.index() == index)
    }

    /// A stable lowercase name for code, storage, URLs and the command line.
    #[must_use]
    pub const fn key(self) -> &'static str {
        match self {
            Self::Dirichlet => "dirichlet",
            Self::Fejer => "fejer",
            Self::Lanczos => "lanczos",
            Self::RaisedCosine => "raised_cosine",
            Self::Jackson => "jackson",
            Self::Gaussian => "gaussian",
        }
    }

    /// The kernel with this key, or `None`.
    #[must_use]
    pub fn from_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kernel| kernel.key() == key)
    }

    /// What the menu says.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Dirichlet => "Dirichlet",
            Self::Fejer => "Fejér",
            Self::Lanczos => "Lanczos σ",
            Self::RaisedCosine => "Raised cosine",
            Self::Jackson => "Jackson",
            Self::Gaussian => "Gaussian",
        }
    }

    /// One line on how the kernel sounds, for the menu's tooltip.
    #[must_use]
    pub const fn description(self) -> &'static str {
        match self {
            Self::Dirichlet => {
                "Plain truncated sum: full weight on every harmonic, with ringing at the edges of square and saw waves."
            }
            Self::Fejer => "Linear taper (Cesàro mean): no ringing, and the darkest of the tapers.",
            Self::Lanczos => "Sinc taper (σ factors): a little ringing, the least dulling.",
            Self::RaisedCosine => "Raised-cosine (Hann) taper: little ringing, mildly dulled.",
            Self::Jackson => "Jackson kernel: no ringing, and a sharper cut than Fejér.",
            Self::Gaussian => "Gaussian taper: very little ringing, and a dark tone.",
        }
    }

    /// The weight of harmonic `harmonic` in a table whose highest harmonic is `highest`,
    /// normalized so that harmonic 1 has weight 1. Zero for a harmonic that the table does not
    /// hold (below 1 or above `highest`).
    ///
    /// For every kernel and every table, `0 ≤ weight ≤ 1` and the weight does not increase with
    /// the harmonic (property-tested).
    #[must_use]
    pub fn weight(self, harmonic: u16, highest: u16) -> f64 {
        if harmonic == 0 || harmonic > highest {
            return 0.0;
        }
        let first = self.raw_weight(1, highest);
        if first <= 0.0 {
            return 0.0;
        }
        self.raw_weight(harmonic, highest) / first
    }

    /// The kernel's own weight `w(h)`, before normalization. `highest` is `M`, so `L = M + 1`.
    pub(crate) fn raw_weight(self, harmonic: u16, highest: u16) -> f64 {
        let h = f64::from(harmonic);
        let length = f64::from(highest) + 1.0;
        let x = h / length;
        match self {
            Self::Dirichlet => 1.0,
            // Fejér (1904): the mean of the first L partial sums weights harmonic h by 1 − h/L.
            Self::Fejer => 1.0 - x,
            // Lanczos, *Applied Analysis* (1956): σ factors sin(πx)/(πx).
            Self::Lanczos => libm::sin(PI * x) / (PI * x),
            // The Hann window, ½(1 + cos πx); see Gottlieb & Shu, SIAM Review 39 (1997).
            Self::RaisedCosine => f64::midpoint(1.0, libm::cos(PI * x)),
            // Jackson (1912), as in Weiße et al., Rev. Mod. Phys. 78, 275 (2006), eq. 71:
            // [(L − h + 1)·cos(πh/(L+1)) + sin(πh/(L+1))·cot(π/(L+1))] / (L + 1).
            Self::Jackson => {
                let next = length + 1.0;
                let angle = PI * h / next;
                let cotangent = libm::cos(PI / next) / libm::sin(PI / next);
                ((length - h + 1.0) * libm::cos(angle) + libm::sin(angle) * cotangent) / next
            }
            // A Gaussian exp(−½(3x)²) as a spectral filter: 3 standard deviations across the
            // table, so the weight at h = L is exp(−4.5) ≈ 1.1 %.
            Self::Gaussian => libm::exp(-0.5 * (3.0 * x) * (3.0 * x)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn indexes_and_keys_round_trip_and_follow_the_order_of_all() {
        for (position, kernel) in Kernel::ALL.into_iter().enumerate() {
            assert_eq!(usize::try_from(kernel.index()), Ok(position));
            assert_eq!(Kernel::from_index(kernel.index()), Some(kernel));
            assert_eq!(Kernel::from_key(kernel.key()), Some(kernel));
            assert!(!kernel.name().is_empty() && !kernel.description().is_empty());
        }
        assert_eq!(Kernel::from_index(6), None);
        assert_eq!(Kernel::from_key("hann"), None);
        assert_eq!(Kernel::default(), Kernel::Dirichlet);
    }

    #[test]
    fn jackson_with_two_moments_gives_one_half_and_zero() {
        // L = 2, worked by hand: g₁ = [2·cos(π/3) + sin(π/3)·cot(π/3)]/3 = (1 + ½)/3 = ½ and
        // g₂ = [1·cos(2π/3) + sin(2π/3)·cot(π/3)]/3 = (−½ + ½)/3 = 0.
        assert!((Kernel::Jackson.raw_weight(1, 1) - 0.5).abs() < 1e-12);
        assert!(Kernel::Jackson.raw_weight(2, 1).abs() < 1e-12);
    }

    #[test]
    fn lanczos_at_one_half_is_two_over_pi() {
        // x = h/L = 1/2 with h = 1 and L = 2 (highest harmonic 1).
        assert!((Kernel::Lanczos.raw_weight(1, 1) - 2.0 / PI).abs() < 1e-12);
    }

    #[test]
    fn fejer_is_zero_at_h_equal_to_l_and_one_minus_x_before_it() {
        assert!(Kernel::Fejer.raw_weight(9, 8).abs() < 1e-15);
        assert!((Kernel::Fejer.raw_weight(2, 7) - 0.75).abs() < 1e-15);
    }

    #[test]
    fn the_raised_cosine_and_gaussian_have_their_published_values() {
        // ½(1 + cos(π/2)) = ½ at x = ½; exp(−½·(3/2)²) at the same point.
        assert!((Kernel::RaisedCosine.raw_weight(1, 1) - 0.5).abs() < 1e-12);
        assert!((Kernel::Gaussian.raw_weight(1, 1) - libm::exp(-1.125)).abs() < 1e-12);
    }

    #[test]
    fn every_taper_reaches_zero_or_nearly_at_the_first_missing_harmonic() {
        for kernel in [Kernel::Fejer, Kernel::Lanczos, Kernel::RaisedCosine] {
            assert!(kernel.raw_weight(65, 64).abs() < 1e-12, "{kernel:?}");
        }
        assert!(Kernel::Jackson.raw_weight(65, 64).abs() < 1e-9);
        assert!((Kernel::Gaussian.raw_weight(65, 64) - 0.011).abs() < 0.001);
    }

    #[test]
    fn normalized_weights_are_bounded_monotone_and_one_at_the_fundamental() {
        bandtable_proptest::check_all!(
            "kernel_weights_bounded_monotone",
            |source| (
                source.usize_in(0, Kernel::ALL.len() - 1),
                u16::try_from(source.i64_in(1, 512)).unwrap_or(1),
            ),
            |(kernel, highest)| {
                let kernel = Kernel::ALL[*kernel];
                let mut previous = kernel.weight(1, *highest);
                if (previous - 1.0).abs() > 1e-12 {
                    return false;
                }
                (2..=*highest).all(|harmonic| {
                    let weight = kernel.weight(harmonic, *highest);
                    let holds = (0.0..=1.0).contains(&weight) && weight <= previous;
                    previous = weight;
                    holds
                })
            }
        );
    }

    #[test]
    fn harmonics_a_table_does_not_hold_have_no_weight() {
        for kernel in Kernel::ALL {
            assert_eq!(kernel.weight(0, 8), 0.0);
            assert_eq!(kernel.weight(9, 8), 0.0);
        }
    }

    #[test]
    fn a_table_with_only_the_fundamental_is_the_same_under_every_kernel() {
        for kernel in Kernel::ALL {
            assert!((kernel.weight(1, 1) - 1.0).abs() < 1e-15, "{kernel:?}");
        }
    }
}
