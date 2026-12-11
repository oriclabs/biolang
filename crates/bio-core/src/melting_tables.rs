//! Published thermodynamic values for melting temperatures: enthalpies in
//! kcal/mol and entropies in cal/(mol K), in 1 M Na+.
//!
//! Each entry is two stacked pairs: the first strand read 5' to 3', the
//! other under it read 3' to 5'. T stands for U in RNA, I for inosine and a
//! `.` for a strand that has ended.

/// The bases above, those below, enthalpy and entropy.
pub type Stack = (&'static [u8; 2], &'static [u8; 2], f64, f64);

/// DNA: Breslauer et al. (1986) PNAS 83:3746-3750.
#[rustfmt::skip]
pub const BRESLAUER_1986: &[Stack] = &[
    (b"AA", b"TT", -9.1, -24.0), (b"AT", b"TA", -8.6, -23.9), (b"TA", b"AT", -6.0, -16.9),
    (b"CA", b"GT", -5.8, -12.9), (b"GT", b"CA", -6.5, -17.3), (b"CT", b"GA", -7.8, -20.8),
    (b"GA", b"CT", -5.6, -13.5), (b"CG", b"GC", -11.9, -27.8), (b"GC", b"CG", -11.1, -26.7),
    (b"GG", b"CC", -11.0, -26.6),
];

/// DNA: Sugimoto et al. (1996) Nucleic Acids Res 24:4501-4505.
#[rustfmt::skip]
pub const SUGIMOTO_1996: &[Stack] = &[
    (b"AA", b"TT", -8.0, -21.9), (b"AT", b"TA", -5.6, -15.2), (b"TA", b"AT", -6.6, -18.4),
    (b"CA", b"GT", -8.2, -21.0), (b"GT", b"CA", -9.4, -25.5), (b"CT", b"GA", -6.6, -16.4),
    (b"GA", b"CT", -8.8, -23.5), (b"CG", b"GC", -11.8, -29.0), (b"GC", b"CG", -10.5, -26.4),
    (b"GG", b"CC", -10.9, -28.4),
];

/// DNA: Allawi & SantaLucia (1997) Biochemistry 36:10581-10594.
#[rustfmt::skip]
pub const ALLAWI_1997: &[Stack] = &[
    (b"AA", b"TT", -7.9, -22.2), (b"AT", b"TA", -7.2, -20.4), (b"TA", b"AT", -7.2, -21.3),
    (b"CA", b"GT", -8.5, -22.7), (b"GT", b"CA", -8.4, -22.4), (b"CT", b"GA", -7.8, -21.0),
    (b"GA", b"CT", -8.2, -22.2), (b"CG", b"GC", -10.6, -27.2), (b"GC", b"CG", -9.8, -24.4),
    (b"GG", b"CC", -8.0, -19.9),
];

/// DNA: SantaLucia & Hicks (2004) Annu Rev Biophys Biomol Struct 33:415-440.
#[rustfmt::skip]
pub const SANTALUCIA_2004: &[Stack] = &[
    (b"AA", b"TT", -7.6, -21.3), (b"AT", b"TA", -7.2, -20.4), (b"TA", b"AT", -7.2, -21.3),
    (b"CA", b"GT", -8.5, -22.7), (b"GT", b"CA", -8.4, -22.4), (b"CT", b"GA", -7.8, -21.0),
    (b"GA", b"CT", -8.2, -22.2), (b"CG", b"GC", -10.6, -27.2), (b"GC", b"CG", -9.8, -24.4),
    (b"GG", b"CC", -8.0, -19.9),
];

/// RNA: Freier et al. (1986) PNAS 83:9373-9377.
#[rustfmt::skip]
pub const FREIER_1986: &[Stack] = &[
    (b"AA", b"TT", -6.6, -18.4), (b"AT", b"TA", -5.7, -15.5), (b"TA", b"AT", -8.1, -22.6),
    (b"CA", b"GT", -10.5, -27.8), (b"GT", b"CA", -10.2, -26.2), (b"CT", b"GA", -7.6, -19.2),
    (b"GA", b"CT", -13.3, -35.5), (b"CG", b"GC", -8.0, -19.4), (b"GC", b"CG", -14.2, -34.9),
    (b"GG", b"CC", -12.2, -29.7),
];

/// RNA: Xia et al. (1998) Biochemistry 37:14719-14735.
#[rustfmt::skip]
pub const XIA_1998: &[Stack] = &[
    (b"AA", b"TT", -6.82, -19.0), (b"AT", b"TA", -9.38, -26.7), (b"TA", b"AT", -7.69, -20.5),
    (b"CA", b"GT", -10.44, -26.9), (b"GT", b"CA", -11.4, -29.5), (b"CT", b"GA", -10.48, -27.1),
    (b"GA", b"CT", -12.44, -32.5), (b"CG", b"GC", -10.64, -26.7), (b"GC", b"CG", -14.88, -36.9),
    (b"GG", b"CC", -13.39, -32.7),
];

/// RNA with G·U pairs: Chen et al. (2012) Biochemistry 51:3508-3522.
#[rustfmt::skip]
pub const CHEN_2012: &[Stack] = &[
    (b"AA", b"TT", -7.09, -19.8), (b"AT", b"TA", -9.11, -25.8), (b"TA", b"AT", -8.5, -22.9),
    (b"CA", b"GT", -11.03, -28.8), (b"GT", b"CA", -11.98, -31.3), (b"CT", b"GA", -10.9, -28.5),
    (b"GA", b"CT", -13.21, -34.9), (b"CG", b"GC", -10.88, -27.4), (b"GC", b"CG", -16.04, -40.6),
    (b"GG", b"CC", -14.18, -35.0), (b"GT", b"TG", -13.83, -46.9), (b"GG", b"TT", -17.82, -56.7),
    (b"AG", b"TT", -3.96, -11.6), (b"TG", b"AT", -0.96, -1.8), (b"TT", b"AG", -10.38, -31.8),
    (b"TG", b"GT", -12.64, -38.9), (b"AT", b"TG", -7.39, -21.0), (b"CG", b"GT", -5.56, -13.9),
    (b"CT", b"GG", -9.44, -24.7), (b"GG", b"CT", -7.03, -16.8), (b"GT", b"CG", -11.09, -28.8),
];

/// RNA above DNA: Sugimoto et al. (1995) Biochemistry 34:11211-11216.
#[rustfmt::skip]
pub const SUGIMOTO_1995: &[Stack] = &[
    (b"TT", b"AA", -11.5, -36.4), (b"GT", b"CA", -7.8, -21.6), (b"CT", b"GA", -7.0, -19.7),
    (b"AT", b"TA", -8.3, -23.9), (b"TG", b"AC", -10.4, -28.4), (b"GG", b"CC", -12.8, -31.9),
    (b"CG", b"GC", -16.3, -47.1), (b"AG", b"TC", -9.1, -23.5), (b"TC", b"AG", -8.6, -22.9),
    (b"GC", b"CG", -8.0, -17.1), (b"CC", b"GG", -9.3, -23.2), (b"AC", b"TG", -5.9, -12.3),
    (b"TA", b"AT", -7.8, -23.2), (b"GA", b"CT", -5.5, -13.5), (b"CA", b"GT", -9.0, -26.1),
    (b"AA", b"TT", -7.8, -21.9),
];

/// Mismatches within a DNA duplex: Allawi & SantaLucia (1997) Biochemistry
/// 36:10581, (1998) Biochemistry 37:2170 and 37:9435, (1998) Nucleic Acids Res
/// 26:2694; Peyret et al. (1999) Biochemistry 38:3468; with inosine, Watkins &
/// SantaLucia (2005) Nucleic Acids Res 33:6258.
#[rustfmt::skip]
pub const DNA_MISMATCH: &[Stack] = &[
    (b"AG", b"TT", 1.0, 0.9), (b"AT", b"TG", -2.5, -8.3), (b"CG", b"GT", -4.1, -11.7),
    (b"CT", b"GG", -2.8, -8.0), (b"GG", b"CT", 3.3, 10.4), (b"GG", b"TT", 5.8, 16.3),
    (b"GT", b"CG", -4.4, -12.3), (b"GT", b"TG", 4.1, 9.5), (b"TG", b"AT", -0.1, -1.7),
    (b"TG", b"GT", -1.4, -6.2), (b"TT", b"AG", -1.3, -5.3), (b"AA", b"TG", -0.6, -2.3),
    (b"AG", b"TA", -0.7, -2.3), (b"CA", b"GG", -0.7, -2.3), (b"CG", b"GA", -4.0, -13.2),
    (b"GA", b"CG", -0.6, -1.0), (b"GG", b"CA", 0.5, 3.2), (b"TA", b"AG", 0.7, 0.7),
    (b"TG", b"AA", 3.0, 7.4), (b"AC", b"TT", 0.7, 0.2), (b"AT", b"TC", -1.2, -6.2),
    (b"CC", b"GT", -0.8, -4.5), (b"CT", b"GC", -1.5, -6.1), (b"GC", b"CT", 2.3, 5.4),
    (b"GT", b"CC", 5.2, 13.5), (b"TC", b"AT", 1.2, 0.7), (b"TT", b"AC", 1.0, 0.7),
    (b"AA", b"TC", 2.3, 4.6), (b"AC", b"TA", 5.3, 14.6), (b"CA", b"GC", 1.9, 3.7),
    (b"CC", b"GA", 0.6, -0.6), (b"GA", b"CC", 5.2, 14.2), (b"GC", b"CA", -0.7, -3.8),
    (b"TA", b"AC", 3.4, 8.0), (b"TC", b"AA", 7.6, 20.2), (b"AA", b"TA", 1.2, 1.7),
    (b"CA", b"GA", -0.9, -4.2), (b"GA", b"CA", -2.9, -9.8), (b"TA", b"AA", 4.7, 12.9),
    (b"AC", b"TC", 0.0, -4.4), (b"CC", b"GC", -1.5, -7.2), (b"GC", b"CC", 3.6, 8.9),
    (b"TC", b"AC", 6.1, 16.4), (b"AG", b"TG", -3.1, -9.5), (b"CG", b"GG", -4.9, -15.3),
    (b"GG", b"CG", -6.0, -15.8), (b"TG", b"AG", 1.6, 3.6), (b"AT", b"TT", -2.7, -10.8),
    (b"CT", b"GT", -5.0, -15.8), (b"GT", b"CT", -2.2, -8.4), (b"TT", b"AT", 0.2, -1.5),
    (b"AI", b"TC", -8.9, -25.5), (b"TI", b"AC", -5.9, -17.4), (b"AC", b"TI", -8.8, -25.4),
    (b"TC", b"AI", -4.9, -13.9), (b"CI", b"GC", -5.4, -13.7), (b"GI", b"CC", -6.8, -19.1),
    (b"CC", b"GI", -8.3, -23.8), (b"GC", b"CI", -5.0, -12.6), (b"AI", b"TA", -8.3, -25.0),
    (b"TI", b"AA", -3.4, -11.2), (b"AA", b"TI", -0.7, -2.6), (b"TA", b"AI", -1.3, -4.6),
    (b"CI", b"GA", 2.6, 8.9), (b"GI", b"CA", -7.8, -21.1), (b"CA", b"GI", -7.0, -20.0),
    (b"GA", b"CI", -7.6, -20.2), (b"AI", b"TT", 0.49, -0.7), (b"TI", b"AT", -6.5, -22.0),
    (b"AT", b"TI", -5.6, -18.7), (b"TT", b"AI", -0.8, -4.3), (b"CI", b"GT", -1.0, -2.4),
    (b"GI", b"CT", -3.5, -10.6), (b"CT", b"GI", 0.1, -1.0), (b"GT", b"CI", -4.3, -12.1),
    (b"AI", b"TG", -4.9, -15.8), (b"TI", b"AG", -1.9, -8.5), (b"AG", b"TI", 0.1, -1.8),
    (b"TG", b"AI", 1.0, 1.0), (b"CI", b"GG", 7.1, 21.3), (b"GI", b"CG", -1.1, -3.2),
    (b"CG", b"GI", 5.8, 16.9), (b"GG", b"CI", -7.6, -22.0), (b"AI", b"TI", -3.3, -11.9),
    (b"TI", b"AI", 0.1, -2.3), (b"CI", b"GI", 1.3, 3.0), (b"GI", b"CI", -0.5, -1.3),
];

/// A mismatch at the end of a DNA duplex, the pair before it first: SantaLucia
/// & Peyret (2001) patent WO 01/94611, tables 2 and 3. The enthalpy printed
/// there for GG/CG, -0.7, cannot be right: with its entropy it gives a free
/// energy of +5.3 where the same row says -0.96. It is -6.9 here, which gives
/// that -0.96.
#[rustfmt::skip]
pub const DNA_TERMINAL_MISMATCH: &[Stack] = &[
    (b"AA", b"TA", -3.1, -7.8), (b"TA", b"AA", -2.5, -6.3), (b"CA", b"GA", -4.3, -10.7),
    (b"GA", b"CA", -8.0, -22.5), (b"AC", b"TC", -0.1, 0.5), (b"TC", b"AC", -0.7, -1.3),
    (b"CC", b"GC", -2.1, -5.1), (b"GC", b"CC", -3.9, -10.6), (b"AG", b"TG", -1.1, -2.1),
    (b"TG", b"AG", -1.1, -2.7), (b"CG", b"GG", -3.8, -9.5), (b"GG", b"CG", -6.9, -19.2),
    (b"AT", b"TT", -2.4, -6.5), (b"TT", b"AT", -3.2, -8.9), (b"CT", b"GT", -6.1, -16.9),
    (b"GT", b"CT", -7.4, -21.2), (b"AA", b"TC", -1.6, -4.0), (b"AC", b"TA", -1.8, -3.8),
    (b"CA", b"GC", -2.6, -5.9), (b"CC", b"GA", -2.7, -6.0), (b"GA", b"CC", -5.0, -13.8),
    (b"GC", b"CA", -3.2, -7.1), (b"TA", b"AC", -2.3, -5.9), (b"TC", b"AA", -2.7, -7.0),
    (b"AC", b"TT", -0.9, -1.7), (b"AT", b"TC", -2.3, -6.3), (b"CC", b"GT", -3.2, -8.0),
    (b"CT", b"GC", -3.9, -10.6), (b"GC", b"CT", -4.9, -13.5), (b"GT", b"CC", -3.0, -7.8),
    (b"TC", b"AT", -2.5, -6.3), (b"TT", b"AC", -0.7, -1.2), (b"AA", b"TG", -1.9, -4.4),
    (b"AG", b"TA", -2.5, -5.9), (b"CA", b"GG", -3.9, -9.6), (b"CG", b"GA", -6.0, -15.5),
    (b"GA", b"CG", -4.3, -11.1), (b"GG", b"CA", -4.6, -11.4), (b"TA", b"AG", -2.0, -4.7),
    (b"TG", b"AA", -2.4, -5.8), (b"AG", b"TT", -3.2, -8.7), (b"AT", b"TG", -3.5, -9.4),
    (b"CG", b"GT", -3.8, -9.0), (b"CT", b"GG", -6.6, -18.7), (b"GG", b"CT", -5.7, -15.9),
    (b"GT", b"CG", -5.9, -16.1), (b"TG", b"AT", -3.9, -10.5), (b"TT", b"AG", -3.6, -9.8),
];

/// An unpaired base at the end of a DNA duplex: Bommarito et al. (2000)
/// Nucleic Acids Res 28:1929-1934.
#[rustfmt::skip]
pub const DNA_DANGLING: &[Stack] = &[
    (b"AA", b".T", 0.2, 2.3), (b"AC", b".G", -6.3, -17.1), (b"AG", b".C", -3.7, -10.0),
    (b"AT", b".A", -2.9, -7.6), (b"CA", b".T", 0.6, 3.3), (b"CC", b".G", -4.4, -12.6),
    (b"CG", b".C", -4.0, -11.9), (b"CT", b".A", -4.1, -13.0), (b"GA", b".T", -1.1, -1.6),
    (b"GC", b".G", -5.1, -14.0), (b"GG", b".C", -3.9, -10.9), (b"GT", b".A", -4.2, -15.0),
    (b"TA", b".T", -6.9, -20.0), (b"TC", b".G", -4.0, -10.9), (b"TG", b".C", -4.9, -13.8),
    (b"TT", b".A", -0.2, -0.5), (b".A", b"AT", -0.7, -0.8), (b".C", b"AG", -2.1, -3.9),
    (b".G", b"AC", -5.9, -16.5), (b".T", b"AA", -0.5, -1.1), (b".A", b"CT", 4.4, 14.9),
    (b".C", b"CG", -0.2, -0.1), (b".G", b"CC", -2.6, -7.4), (b".T", b"CA", 4.7, 14.2),
    (b".A", b"GT", -1.6, -3.6), (b".C", b"GG", -3.9, -11.2), (b".G", b"GC", -3.2, -10.4),
    (b".T", b"GA", -4.1, -13.1), (b".A", b"TT", 2.9, 10.4), (b".C", b"TG", -4.4, -13.1),
    (b".G", b"TC", -5.2, -15.0), (b".T", b"TA", -3.8, -12.6),
];

/// An unpaired base at the end of an RNA duplex: Turner & Mathews (2010)
/// Nucleic Acids Res 38:D280-D282.
#[rustfmt::skip]
pub const RNA_DANGLING: &[Stack] = &[
    (b".T", b"AA", -4.9, -13.2), (b".T", b"CA", -0.9, -1.3), (b".T", b"GA", -5.5, -15.1),
    (b".T", b"TA", -2.3, -5.5), (b".G", b"AC", -9.0, -23.5), (b".G", b"CC", -4.1, -10.6),
    (b".G", b"GC", -8.6, -22.2), (b".G", b"TC", -7.5, -20.31), (b".C", b"AG", -7.4, -20.3),
    (b".C", b"CG", -2.8, -7.7), (b".C", b"GG", -6.4, -16.4), (b".C", b"TG", -3.6, -9.7),
    (b".T", b"AG", -4.9, -13.2), (b".T", b"CG", -0.9, -1.3), (b".T", b"GG", -5.5, -15.1),
    (b".T", b"TG", -2.3, -5.5), (b".A", b"AT", -5.7, -16.1), (b".A", b"CT", -0.7, -1.9),
    (b".A", b"GT", -5.8, -16.4), (b".A", b"TT", -2.2, -6.8), (b".G", b"AT", -5.7, -16.1),
    (b".G", b"CT", -0.7, -1.9), (b".G", b"GT", -5.8, -16.4), (b".G", b"TT", -2.2, -6.8),
    (b"AT", b".A", -0.5, -0.6), (b"CT", b".A", 6.9, 22.6), (b"GT", b".A", 0.6, 2.6),
    (b"TT", b".A", 0.6, 2.6), (b"AG", b".C", -1.6, -4.5), (b"CG", b".C", 0.7, 3.2),
    (b"GG", b".C", -4.6, -14.8), (b"TG", b".C", -0.4, -1.3), (b"AC", b".G", -2.4, -6.1),
    (b"CC", b".G", 3.3, 11.6), (b"GC", b".G", 0.8, 3.2), (b"TC", b".G", -1.4, -4.2),
    (b"AT", b".G", -0.5, -0.6), (b"CT", b".G", 6.9, 22.6), (b"GT", b".G", 0.6, 2.6),
    (b"TT", b".G", 0.6, 2.6), (b"AA", b".T", 1.6, 6.1), (b"CA", b".T", 2.2, 8.1),
    (b"GA", b".T", 0.7, 3.5), (b"TA", b".T", 3.1, 10.6), (b"AG", b".T", 1.6, 6.1),
    (b"CG", b".T", 2.2, 8.1), (b"GG", b".T", 0.7, 3.5), (b"TG", b".T", 3.1, 10.6),
];
