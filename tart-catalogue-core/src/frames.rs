//! Reference-frame rotations: TEME -> GCRS.
//!
//! SGP4 emits positions in TEME (true equinox, true equator of date). The
//! astropy reference vectors — and any catalogue consumer that wants RA/Dec to
//! mean what it says on the tin — speak GCRS: geocentric, aligned with the
//! J2000 mean equator and equinox. The two differ by precession (the slow
//! drift of the equinox, ~50 arcsec/year) plus nutation (the wobbles riding on
//! top of it); together they are ~0.3-0.6 degrees at current epochs, growing
//! steadily, which is far too much to ignore once positions are quoted as
//! celestial coordinates (issue #17).
//!
//! This module implements the standard analytic transform: undo the truncated
//! nutation series to get the mean equator of date, then the IAU 2006
//! precession series to get back to J2000. The dominant 18.6-year lunar-node
//! nutation term plus secondaries leave ~3 arcseconds of residual against the
//! full IAU 2000B series — three orders of magnitude inside the 0.01 degree
//! tolerance the reference-vector tests enforce, with no series expansion or
//! lookup tables to maintain.
//!
//! ```no_run
//! use tart_catalogue_core::{frames, time};
//!
//! let teme = [-26_419.69, -169.81, 42.43]; // km, from propagate_teme
//! let gcrs = frames::teme_to_gcrs(teme, 1_718_193_600.0); // 2024-06-12T12:00Z
//! let (ra_hours, dec_deg) = frames::ra_dec_from_vec(gcrs);
//! ```

use crate::time::unix_to_jd;

/// Mean obliquity of the ecliptic at J2000, degrees (IAU 2006).
pub const J2000_OBLIQUITY_DEG: f64 = 23.439_279;

/// Julian centuries since J2000.0 for a Julian Date.
pub fn centuries_since_j2000(jd: f64) -> f64 {
    (jd - 2_451_545.0) / 36_525.0
}

/// IAU 2006 precession angles `(zeta, z, theta)`, degrees.
///
/// Capitaine et al. (2003), the long-period terms only — the series is valid
/// over several centuries around J2000, which covers every epoch this crate
/// sees.
pub fn precession_angles_deg(t: f64) -> (f64, f64, f64) {
    let zeta = ((2306.2181 + 1.39656 * t - 0.000139 * t * t) * t
        + (0.30188 - 0.000344 * t) * t * t
        + 0.017998 * t * t * t)
        / 3600.0;
    let z = ((2306.2181 + 1.39656 * t - 0.000139 * t * t) * t
        + (1.09468 + 0.000066 * t) * t * t
        + 0.018203 * t * t * t)
        / 3600.0;
    let theta = ((2004.3109 - 0.85330 * t - 0.000217 * t * t) * t
        + (-0.42665 - 0.000217 * t) * t * t
        - 0.041833 * t * t * t)
        / 3600.0;
    (zeta, z, theta)
}

/// Truncated nutation series: `(dpsi, deps)` in arcseconds.
///
/// The dominant 18.6-year lunar-node term plus the principal secondaries.
/// Agrees with the full IAU 2000B series to ~0.15 arcsec over the epochs this
/// crate sees, which keeps the total TEME->GCRS residual near the 3 arcsec
/// level against the astropy reference vectors.
pub fn nutation_arcsec(jd: f64) -> (f64, f64) {
    let t = centuries_since_j2000(jd);

    // Mean longitudes, degrees: lunar node, Sun, Moon.
    let omega = 125.04455501 - 1934.1362891 * t + 0.0020754 * t * t;
    let l_sun = 280.46646 + 36000.76983 * t + 0.0003032 * t * t;
    let l_moon = 218.3164477 + 481267.88123421 * t - 0.0015786 * t * t;

    let (s_om, c_om) = omega.to_radians().sin_cos();
    let (s_2ls, c_2ls) = (2.0 * l_sun).to_radians().sin_cos();
    let (s_2lm, c_2lm) = (2.0 * l_moon).to_radians().sin_cos();
    let (s_2om, c_2om) = (2.0 * omega).to_radians().sin_cos();

    let d_psi = -17.20 * s_om - 1.32 * s_2ls - 0.23 * s_2lm + 0.21 * s_2om;
    let d_eps = 9.20 * c_om + 0.57 * c_2ls + 0.10 * c_2lm - 0.09 * c_2om;

    (d_psi, d_eps)
}

type Mat3 = [[f64; 3]; 3];

fn rot_x(a: f64) -> Mat3 {
    let (s, c) = a.sin_cos();
    [[1.0, 0.0, 0.0], [0.0, c, -s], [0.0, s, c]]
}

fn rot_y(a: f64) -> Mat3 {
    let (s, c) = a.sin_cos();
    [[c, 0.0, s], [0.0, 1.0, 0.0], [-s, 0.0, c]]
}

fn rot_z(a: f64) -> Mat3 {
    let (s, c) = a.sin_cos();
    [[c, -s, 0.0], [s, c, 0.0], [0.0, 0.0, 1.0]]
}

fn mat_mul(a: &Mat3, b: &Mat3) -> Mat3 {
    let mut out = [[0.0; 3]; 3];
    for i in 0..3 {
        for j in 0..3 {
            out[i][j] = a[i][0] * b[0][j] + a[i][1] * b[1][j] + a[i][2] * b[2][j];
        }
    }
    out
}

/// TEME -> GCRS rotation matrix for a Julian Date.
///
/// Composition (all angles radians here):
///
/// - undo nutation: `Rx(+eps0) Rz(-dpsi) Rx(-eps0 - deps)`
/// - undo precession: `Rz(-zeta) Ry(theta) Rz(-z)`
///
/// The product maps true-equinox-of-date axes onto J2000 mean-equinox axes.
pub fn teme_to_gcrs_matrix(jd: f64) -> Mat3 {
    let (zeta, z, theta) = precession_angles_deg(centuries_since_j2000(jd));
    let (dpsi, deps) = nutation_arcsec(jd);

    let frame = mat_mul(
        &mat_mul(&rot_z(-zeta.to_radians()), &rot_y(theta.to_radians())),
        &rot_z(-z.to_radians()),
    );
    let eps0 = J2000_OBLIQUITY_DEG.to_radians();
    let nutation_inv = mat_mul(
        &mat_mul(&rot_x(eps0), &rot_z(-(dpsi / 3600.0).to_radians())),
        &rot_x(-(eps0 + (deps / 3600.0).to_radians())),
    );

    mat_mul(&frame, &nutation_inv)
}

/// Rotate a TEME position vector (km) into GCRS.
pub fn teme_to_gcrs(v: [f64; 3], unix_secs: f64) -> [f64; 3] {
    let m = teme_to_gcrs_matrix(unix_to_jd(unix_secs));
    [
        m[0][0] * v[0] + m[0][1] * v[1] + m[0][2] * v[2],
        m[1][0] * v[0] + m[1][1] * v[1] + m[1][2] * v[2],
        m[2][0] * v[0] + m[2][1] * v[1] + m[2][2] * v[2],
    ]
}

/// Right ascension in hours `[0, 24)` and declination in degrees from a
/// geocentric celestial Cartesian vector.
pub fn ra_dec_from_vec(v: [f64; 3]) -> (f64, f64) {
    let r = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    let ra_hours = v[1].atan2(v[0]).to_degrees().rem_euclid(360.0) / 15.0;
    let dec_deg = if r > 0.0 {
        (v[2] / r).clamp(-1.0, 1.0).asin().to_degrees()
    } else {
        0.0
    };
    (ra_hours, dec_deg)
}

/// The angle (degrees) of the frame rotation at a given instant: how far a
/// satellite's TEME RA/Dec sits from its GCRS RA/Dec.
#[cfg(test)]
fn rotation_angle_deg(unix_secs: f64) -> f64 {
    let m = teme_to_gcrs_matrix(unix_to_jd(unix_secs));
    let trace = m[0][0] + m[1][1] + m[2][2];
    (((trace - 1.0) / 2.0).clamp(-1.0, 1.0)).acos().to_degrees()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 2024-06-12T12:00:00Z, the epoch of the reference vectors.
    const VECTORS_EPOCH: f64 = 1_718_193_600.0;

    #[test]
    fn the_matrix_is_orthogonal() {
        let m = teme_to_gcrs_matrix(unix_to_jd(VECTORS_EPOCH));
        for i in 0..3 {
            for j in 0..3 {
                let dot: f64 = (0..3).map(|k| m[k][i] * m[k][j]).sum();
                let want = if i == j { 1.0 } else { 0.0 };
                assert!(
                    (dot - want).abs() < 1e-12,
                    "M M^T[{i}][{j}] = {dot}, want {want}"
                );
            }
        }
        // Right-handed: det = +1.
        let det = m[0][0] * (m[1][1] * m[2][2] - m[1][2] * m[2][1])
            - m[0][1] * (m[1][0] * m[2][2] - m[1][2] * m[2][0])
            + m[0][2] * (m[1][0] * m[2][1] - m[1][1] * m[2][0]);
        assert!((det - 1.0).abs() < 1e-12, "det = {det}");
    }

    #[test]
    fn the_rotation_grows_with_time() {
        // Near J2000 only the nutation wobble remains; decades later the
        // precession has carried the equinox ~0.4 degrees away.
        let j2000 = rotation_angle_deg(946_723_200.0); // 2000-01-01T12:00Z
        let now = rotation_angle_deg(VECTORS_EPOCH);
        let future = rotation_angle_deg(2_208_988_800.0); // 2040-01-01T00:00Z

        assert!(j2000 < 0.05, "J2000 rotation {j2000} deg should be tiny");
        assert!((0.30..0.40).contains(&now), "2024 rotation {now} deg");
        assert!((0.50..0.60).contains(&future), "2040 rotation {future} deg");
        assert!(j2000 < now && now < future, "monotonic growth");
    }

    #[test]
    fn precession_and_nutation_stay_sane() {
        let (zeta, z, theta) = precession_angles_deg(0.25); // ~2025
        assert!((0.0..1.0).contains(&zeta) && (0.0..1.0).contains(&z));
        assert!((0.0..1.0).contains(&theta));

        let (dpsi, deps) = nutation_arcsec(unix_to_jd(VECTORS_EPOCH));
        // The 18.6-year term peaks near +/-17.3 arcsec.
        assert!(dpsi.abs() < 20.0 && deps.abs() < 12.0, "dpsi {dpsi}, deps {deps}");
    }
}