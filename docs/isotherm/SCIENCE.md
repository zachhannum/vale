# Isotherm: science

This document gives the equations of the climate model of Isotherm and the published source of each part. `docs/isotherm/DESIGN.md` gives the plan of the model. Each task that adds a part of the model adds its equations and its sources here.

The equations use SI units unless a line says otherwise. A constant with the subscript 0 is the value of the Earth preset. The free constants of each part are tuned against the Earth preset, and the tuned values go in the code next to the step that uses them.

## Rules for sources

The model comes from published papers, textbooks, and public data. The project can also use public information about other apps, such as a store page or a manual. It must not copy the code, the text, the names, or the art of another app or model.

The project must not copy code from these climate models. Their licenses are GPL or not clear. You can read their papers and cite them, but you must not read their code to write the code of Isotherm.

| Model | Paper |
| --- | --- |
| PlaSim | Fraedrich, K., Jansen, H., Kirk, E., Luksch, U., & Lunkeit, F. (2005). The Planet Simulator: Towards a user friendly model. Meteorologische Zeitschrift, 14(3), 299–304. https://doi.org/10.1127/0941-2948/2005/0043 |
| ExoPlaSim | Paradise, A., Macdonald, E., Menou, K., Lee, C., & Fan, B. (2022). ExoPlaSim: Extending the Planet Simulator for exoplanets. Monthly Notices of the Royal Astronomical Society, 511(3), 3272–3303. https://doi.org/10.1093/mnras/stac172 |
| Isca | Vallis, G. K., Colyer, G., Geen, R., Gerber, E., Jucker, M., Maher, P., Paterson, A., Pietschnig, M., Penn, J., & Thomson, S. I. (2018). Isca, v1.0: A framework for the global modelling of the atmospheres of Earth and other planets at varying levels of complexity. Geoscientific Model Development, 11(3), 843–859. https://doi.org/10.5194/gmd-11-843-2018 |

## Tier 1: energy balance

### Grid and operators

The grid is an equiangular cube sphere: each face of a cube is split into `n` by `n` cells of equal angle, and the faces are pressed onto the sphere. The area of a cell is exact. On a face with flat coordinates `a` and `b`, the area between the face center and the point `(a, b)` is `atan(ab / sqrt(1 + a² + b²))`.

Each cell has four neighbors, one through each edge, also at the face edges and at the corners. Values and vectors are on the cell centers. A vector is a 3D tangent vector, so the operators need no basis for each face.

The operators are finite-volume operators.

- The gradient of a cell is a least-squares fit to its four neighbors, in the gnomonic plane (the plane that touches the sphere at the cell center), with weights `1/r²`.
- A value at an edge is the mean of the two linear reconstructions `q + ∇q · r` from the cells on its two sides. Across a face edge, the two cell centers are not opposite the edge midpoint, so the mean of the two cell values has a large error there.
- The divergence of `u` is `(1/A) Σ L (u_e · n)`, with `L` the length of an edge, `n` its outward normal, and `u_e` the reconstructed vector at its midpoint.
- The Laplacian `∇·(k∇q)` takes the mean gradient at each edge and replaces its part along the line between the two centers with `(q_j − q_i) / d`. This is the correction for a grid that is not orthogonal.
- The advection `−∇·(uq)` takes the reconstructed value of the upwind cell. A Barth–Jespersen limiter can keep each edge value within the values of the cell and its neighbors.

The Laplacian and the advection conserve the total of `q` to rounding. On the unit sphere at `n = 32`, the Laplacian of a spherical harmonic has an RMS error of 1 to 2 %. Its largest error, near 6 %, is at the face edges, and it does not get smaller on a finer grid.

Sources: Ronchi, Iacono, and Paolucci (1996), Rančić, Purser, and Mesinger (1996), Barth and Jespersen (1989), Jasak (1996), Ferziger and Perić (2002).

### Energy balance of a cell

Each cell has a temperature `T` of its air column, at sea level. A land cell also has a ground temperature `T_g`, and the floes of a sea cell have a surface temperature `T_i`. The change of each temperature in a step is the sum of the flows of energy into it.

```
C_a dT/dt = S_a − OLR + F + ∇·(D ∇h) + F_tide
C_g dT_g/dt = S_g − F − W
```

`C_a` is the heat capacity of the air column, and `C_g` is the heat capacity of the ground. `S_a` and `S_g` are the light of the star that the air and the ground absorb. `OLR` is the outgoing infrared of the air. `F` is the heat that the surface gives to the air, and `W` is the infrared of the surface that goes through the air to space. `D` is the diffusivity, `h` is the moist static energy, and `F_tide` is the tidal heat flux from below. Open water shares the temperature of its air column, and its mixed layer adds to `C_a`. The section "Heat capacity" gives the floes.

The surface air temperature of a cell, 2 m above the ground, is between the ground and the air. The section "Lapse rate" gives it.

Sources: North (1975), Budyko (1969), Sellers (1969), North, Cahalan, and Coakley (1981).

### Insolation

The orbit is a Kepler ellipse. The mean anomaly `M` grows at a fixed rate, and the eccentric anomaly `E` and the true anomaly `ν` follow from it.

```
M = E − e sin E
tan(ν/2) = sqrt((1 + e) / (1 − e)) tan(E/2)
r = a (1 − e cos E)
```

The declination `δ` of the star follows from the tilt `ε` and the true longitude `λ = ν + ϖ`, where `ϖ` is the longitude of the periapsis. The hour angle `H` follows from the longitude of the cell and the angle of the planet about its axis.

```
sin δ = sin ε sin λ
cos Z = sin φ sin δ + cos φ cos δ cos H
S = S_star (a_ref / r)² max(0, cos Z)
```

`φ` is the latitude, `Z` is the zenith angle, and `S_star` is the flux of the star at the distance `a_ref`. The model takes the mean of `S` over each step. The angle of the planet about its axis advances with the length of the solar day. A tidally locked world has a solar day of infinite length, so `H` does not change. A 3:2 resonance follows from the same equations.

The mean of `S` over one day follows from the hour angle `H₀` of sunset. `H₀ = 0` in the polar night, and `H₀ = π` in the polar day.

```
cos H₀ = −tan φ tan δ, clamped to [−1, 1]
Q_day = (S_star / π) (a_ref / r)² (H₀ sin φ sin δ + cos φ cos δ sin H₀)
```

Each model year has 360 steps of equal length, a twelfth of the orbital period for each month of 30 steps. The orbital period follows from the third law of Kepler with the masses of the star and the planet. The year starts at 79/365.25 of the period before the northern spring equinox, so month 0 is January on the Earth. The planet turns at its sidereal rate, and the star is over longitude 0 at periapsis. Newton's method with 8 iterations solves `M = E − e sin E`.

The mean of `S` over a step uses `δ` and `r` at the middle of the step and the change of `H` over the step. The integral of `max(0, a + b cos H)` over any interval of `H` follows from `H₀` in closed form, with `a = sin φ sin δ` and `b = cos φ cos δ`. A step of a fast rotator covers about one day, so its mean is close to `Q_day`. A step of a slow rotator covers a part of a day, so the model resolves the day and the night.

Sources: Berger (1978).

### Star spectrum and two bands

The star is a black body at the temperature `T_star`. The fraction `f_vis` of its energy below the wavelength `λ_c = 0.7 µm` is the integral of the Planck function to `λ_c`, divided by `σ T_star⁴`. The rest is the near-infrared band. The integral is the series of Widger and Woodall (1976), with `x = h c / (k λ_c T_star)`:

```
f_vis = (15 / π⁴) Σ_n (e^(−n x) / n) (x³ + 3x²/n + 6x/n² + 6/n³)
α = f_vis α_vis + (1 − f_vis) α_nir
```

`f_vis` is 0.49 for the Sun at 5,772 K and 0.10 for a red dwarf at 3,200 K.

Snow and ice have a high albedo in the visible band and a low albedo in the near-infrared band. A cool star puts more of its energy in the near-infrared band, so the ice of its planets absorbs more of the light.

Sources: Widger and Woodall (1976), Joshi and Haberle (2012), Shields et al. (2013).

### Binary stars

Each star of a binary gives its own `S`, from its own position and its own spectrum. The cell adds the two values, and each band adds the two shares.

Source: Forgan (2014).

### Gray atmosphere

The atmosphere has one optical depth `τ` for the infrared. The outgoing flux follows from the Eddington approximation of a gray atmosphere.

```
OLR = σ T⁴ / (1 + 3τ/4)
τ = (p_s / p_0)^n (τ_0 + k_CO2 ln(c_CO2 / c_CO2,0) + k_CH4 (sqrt(c_CH4) − sqrt(c_CH4,0)) + k_H2O ln(1 + q / q_ref))
```

`p_s` is the surface pressure. Pressure broadening makes the lines wider, so the optical depth grows faster than the mass of the air. Robinson and Catling (2012), Eq. 6, p. 3, give `n = 2` for a well-mixed gas with pressure-broadened lines, and `n = 1` only where the opacity does not depend on the pressure. The model uses `n = 2`. The terms in CO2 and CH4 follow the forms of the radiative forcing of Myhre et al. (1998). The term in water vapor uses the specific humidity `q` at the surface temperature of the cell, so the water vapor feedback follows. The forcing of water vapor grows with the logarithm of `q`, as the forcing of CO2 does, so the feedback stays near 1.6 W/m² per K over the temperatures of the Earth.

A change of `τ` of 1 changes the OLR of the Earth by about 110 W/m², so `k_CO2 = 5.35 / 110` and `k_CH4 = 1.14 / 110`, from the coefficients of Myhre et al. The values `τ_0 = 0.276`, `k_H2O = 0.25`, and `q_ref = 0.001` give `τ = 0.84` and an OLR of 239 W/m² at 288 K.

A surface that is warmer or colder than its air sends more or less infrared to space. The share of the infrared of the surface that goes through the air is `exp(−1.66 τ)`, with 1.66 the diffusivity factor for a flux. The infrared that the air absorbs goes into `F`.

```
W = exp(−1.66 τ) σ (T_g⁴ − T_a⁴)
F_lw = (1 − exp(−1.66 τ)) σ (T_g⁴ − T_a⁴)
```

`T_a` is the air at the height of the cell. A surface at the temperature of its air adds nothing, so the OLR of the air stays tuned.

Sources: Pierrehumbert (2010), Frierson, Held, and Zurita-Gotor (2006), Myhre et al. (1998).

### Heat capacity

```
C_ocean = ρ_w c_w H_mix
C_g = ρ_s c_s H_soil
C_a = p_s c_p / g
```

The slab ocean has a mixed layer of fixed depth `H_mix`, 50 m in the Earth preset, the depth of the slab ocean of the Earth-like model of Popp and Eggl (2017), p. 10. The ground has a layer of 2 m with a heat capacity of 2.1 × 10⁶ J/(m³ K). Allen et al. (1998), chapter 3, Eqs. 41 to 43, give that heat capacity and a depth of 2 m or more for the soil that follows the monthly change of the temperature. Open water adds `C_ocean` to the heat capacity of its air column.

The ground and the air exchange heat by the bulk formula of the surface layer, and by the infrared of the section "Gray atmosphere".

```
F = ρ c_p C_H |U| (T_g − T_a) + ρ L_v C_H |U| β (q_s(T_g) − RH q_s(T_a)) + F_lw
```

This is Eq. 3.15 of the documentation of the IFS of ECMWF (2021), p. 38, with neutral coefficients. Tier 1 has no winds and no water cycle, so `ρ c_p C_H |U| = 13.7 W/(m² K)` and the wetness `β = 0.18` are tuned to the checks of the Earth preset. Over water and ice, `β = 1`. The latent heat goes into the air of the same cell.

Sea ice covers a share `A` of a sea cell, with a mean thickness `h`. The floes have the thickness `h / A`. Their surface has no heat capacity, as in a zero-layer model of sea ice. It takes its share of the light, the heat that the ice conducts from the water at the freezing point `T_f`, and the flux `F` to the air.

```
k (T_f − T_i) + S_i − F(T_i) − W(T_i) = 0
k = 1 / (h_i / k_i + h_s / k_s)
```

`h_s` is the depth of the snow on the floes. A surface that would pass the melting point stays at it, and the rest of its heat melts the snow and then the ice. The conduction grows the ice at its base. The open water between the floes stays at `T_f`. It takes its share of the light and gives heat to the air. When it loses heat, new ice forms in it. When it gains heat, the floes melt.

The share `A` follows the thermodynamic part of the sea-ice model of Hibler, as Hibler and Ackley (1982) give it in Eqs. 5 and 6, p. 126:

```
dA/dt = (f_0 / h_0) (1 − A)   when new ice forms in the open water
dA/dt = (A / 2h) dh/dt        when the ice melts
```

`f_0 (1 − A)` is the growth of new ice in the open water. `h_0 = 1.48 m` and the largest share `A_max = 0.89` are tuned to the sea-ice extent of the checks. Hibler and Ackley use `h_0 = 1.0 m` for the Weddell Sea and give 0.5 m for the Arctic. The ice extent counts the cells with `A ≥ 0.15`.

Snow falls on the floes as on land. It covers a share `h_s / (h_s + 0.02 m)` of the floes, Eq. 34 of Briegleb et al. (2004), p. 20. The snow has a density of 330 kg/m³ and a conductivity of 0.31 W/(m K), and the ice has a conductivity of 2.0 W/(m K), from the list of constants of Briegleb et al., p. 65.

The mixed layer carries heat between the sea cells, with no flux across a coast.

```
C_ocean dT/dt = … + ∇·(C_ocean K_o ∇T)
```

A cell under ice holds its water at `T_f`, and the heat that reaches it melts the ice from below. `K_o = 2.6 × 10³ m²/s` is the global mean eddy diffusivity at the surface of Roach et al. (2018), from pairs of drifters. The diffusion stands for the eddies only, because the gyres and the Ekman transport carry the rest of the heat. The flux between two cells uses the difference of their temperatures over the distance between their centers, so the diffusion conserves heat and its matrix is symmetric. Conjugate gradients with a Jacobi preconditioner solve it after the step of the air, to a relative residual of 10⁻¹⁰.

On the GPU, a Chebyshev iteration with a Jacobi preconditioner solves the diffusion, because it needs no sums over all cells. The unknown is the change of the temperature of each open cell. With the preconditioner, the eigenvalues of the system are in `[1 − s, 1 + s]`. `s` is the largest share of the edge terms in the diagonal of a sea cell, with the edges to all its sea neighbors. Thus the bound holds for each state of the ice. The iteration count decreases the error by a factor of 2 × 10⁶, with at most 200 iterations. The Earth preset needs 6 iterations at `n = 32` and 33 at `n = 256`.

Sources: Hibler and Ackley (1982), Briegleb et al. (2004), ECMWF (2021), Saad (2003), Roach et al. (2018).

### Transport of moist static energy

The heat transport is a diffusion of the moist static energy `h` on the sphere.

```
h = c_p T + L_v q
q = RH q_s(T)
q_s(T) = 0.622 e_s(T) / p_s
e_s(T) = 611.2 exp(17.67 (T − 273.15) / (T − 29.65))
```

`RH` is 0.8 in tier 1, as in the diffusive model of Armour et al. (2019), p. 4 of their revised manuscript, after Hwang and Frierson (2010). The formula of `e_s` is the formula of Bolton (1980), in Pa. The diffusivity scales with the pressure, the heat capacity of the air, the molar mass, and the rotation rate.

```
D = D_0 (p_s / p_0) (c_p / c_p,0) (m_0 / m)² (Ω_0 / Ω)²
```

The flux is `(p_s / g) D ∇h`. Tier 1 has no molar mass and one `c_p`, so those factors are 1. The factor `(Ω_0 / Ω)²` is at most 100.

The eddies of the mid-latitudes carry more heat when the gradient of the temperature is steeper, so the diffusivity is larger in winter. Lu et al. (2022), Eq. 2, p. 3529, give `D ∝ β⁻² (∂T/∂y)³`, with `β` and the gradient averaged between 25° and 55° of latitude. Their `β⁻²` is the factor `(Ω_0 / Ω)²` at a fixed gradient. Each hemisphere has its own diffusivity:

```
D = D_0 (p_s / p_0) (Ω_0 / Ω)² (G / G_0)^n
```

`G` is the difference of the mean air temperature at sea level between the bands 25° to 35° and 45° to 55° of the hemisphere, over the distance between them. An edge between the hemispheres takes the mean of their two values. The exponent of Lu et al., 3, gives an Arctic that takes in about 155 W/m² in winter, so `n = 2.6` is tuned to the energy budget of the north polar cap of Serreze et al. (2007), Table 1: a convergence of about 110 W/m² in winter and 94 W/m² in summer. `D_0 = 0.88 × 10⁶ m²/s` at `G_0 = 6.3 × 10⁻⁶ K/m` is tuned to the checks of the Earth preset. Hwang and Frierson (2010) give `1.06 × 10⁶ m²/s` for a model without an ice-albedo feedback. Lu et al. tested the form in an energy balance model of the yearly mean, not of the seasons.

Sources: Hwang and Frierson (2010), Frierson, Held, and Zurita-Gotor (2007), Bolton (1980), Williams and Kasting (1997), Lu et al. (2022), Serreze et al. (2007).

### Snow, ice, and albedo feedback

Each surface has an albedo `α_s` in the visible band and in the near-infrared band.

| Surface | Visible | Near-infrared | Source |
| --- | --- | --- | --- |
| Sea | 0.06 | 0.06 | Séférian et al. (2018), p. 327 and p. 332 |
| Open ground | 0.10 | 0.30 | Crops and short grass of BATS, Dickinson et al. (1993) |
| Snow | 0.96 | 0.68 | Briegleb et al. (2004), Eq. 28, p. 18 |
| Sea ice | 0.73 | 0.33 | Briegleb et al. (2004), Eq. 32, p. 19 |

In the core, the floes get darker as they melt. Over the last kelvin below the melting point, the albedo of bare ice drops linearly by up to 0.075 in both bands, and the albedo of the snow on the ice drops by up to 0.10 in the visible band and 0.15 in the near-infrared band. The drop stands for the melt ponds and the wet snow. The values are those of the CCSM3 sea ice of Briegleb et al. (2004), as the CICE 4.1 manual gives them for its option `ccsm3` (Hunke and Lipscomb 2010, pp. 27–28).

The albedo at the top of the atmosphere in each band comes from the single-layer model of Donohoe and Battisti (2011). One pass through the air and the clouds reflects a share `R` of the light and absorbs a share `A`. The rest goes through, and the reflections between the surface and the atmosphere repeat:

```
α_b = R + α_s,b (1 − R − A)² / (1 − α_s,b R)
```

The section "Star spectrum and two bands" weights the two bands. A cell takes `α = α_open + (α_cover − α_open) f`, with `f` the share of the cell under snow or sea ice. The albedo of the floes mixes the ice and its snow in the same way. `R` and `A` are the same in both bands.

The same single layer splits the light that a cell absorbs between the surface and the air. The surface absorbs `S (1 − R − A)(1 − α_s) / (1 − α_s R)` in each band, and the air absorbs the rest. The two parts add up to `S (1 − α_b)`.

The equation is Eq. 1 of Donohoe and Battisti, p. 4404, and the first term `R` is the atmospheric part of the planetary albedo, their Eq. 4 on p. 4405. `R_0 = 0.264` and `A_0 = 0.25` at sea level are tuned to the Earth preset. `R_0` is the reflection at the cloud cover `c_0` of the section "Clouds", and the reflection changes with the cloud cover of each step. Donohoe and Battisti give a global atmospheric part of 0.262 from CERES, with a planetary albedo of 0.298, in their Table 2 on p. 4406. They give an absorption of about 25 % for each pass in the tropics and about 15 % at high latitudes, with still smaller values over the highest topography, on p. 4405.

The air reflects and absorbs in proportion to its mass above the ground, so the ground of a high cell gets more of the light:

```
R = R_0 m(z)
A = A_0 m(z)
m(z) = (1 − Γ z / T_0)^(g / (R_d Γ))
```

`m(z)` is the share of the mass of the air above the mean height `z` of the land of the cell, from the pressure of the troposphere of the standard atmosphere, Eq. 1.17 of Stull (2017), p. 12, with `T_0 = 288.15 K` and the gas constant of dry air `R_d = 287.053 J/(kg K)`. On the Earth, `m` is 0.53 at 5,000 m. A sea cell has `m = 1`. Donohoe and Battisti find that the absorption follows the water vapor of the column, with a spatial correlation of 0.92, on p. 4405. The water vapor and the clouds are mostly in the low air, so a share of the mass is the simplest measure of the air that a high cell does not have. The optical depth `τ` uses the surface pressure of the planet, not the pressure at the height of the cell.

Snow on land is a mass `S` of water, in kg/m². The temperature of a step has a normal spread with the standard deviation `σ = 4.5 K` about its mean `T`, as in the degree-day model of Reeh (1991). The share of the precipitation that falls as snow is the share of that spread below `T_s = 1 °C`, the mean threshold of the Northern Hemisphere of Jennings et al. (2018), p. 1. `σ = 4.5 K` is tuned to the snow line of the belt of land along the equator. The melt follows the positive degree days of the spread, in the closed form of Calov and Greve (2005):

```
P_snow = P (1/2) erfc((T − T_s) / (√2 σ))
PDD = σ/√(2π) exp(−T² / (2σ²)) + (T/2) erfc(−T / (√2 σ))
M = DDF_snow PDD
```

`T` is in °C here, the surface air temperature of the band of height, and `PDD` is in K for each day. `DDF_snow = 3 mm` of water for each K and each day, from Reeh (1991). Braithwaite (1995) gives 2.9 to 3.7 mm from a model of the energy balance, and Hock (2003) gives 2.5 to 5.7 mm for most sites. The melt takes its latent heat from the ground. `erfc` uses the approximation 7.1.26 of Abramowitz and Stegun (1964).

The land of each cell has four bands of height, each a quarter of its land texels, from the lowest to the highest. Each band has its own snow. The ground warms or cools the air in a layer of depth `z_s` above it. A band above the mean height of its cell reaches out of that layer, and a band at or below the mean height stays in it:

```
T_band = T_a − Γ Δz + (T_2m − T_a) exp(−max(Δz, 0) / z_s)
```

`T_a` and `T_2m` are the free air and the surface air of the cell at its mean height, and `Δz` is the height of the band above the mean height. A plateau fills the bands near the mean height of its cells, so its air takes the warmth of its ground. An isolated peak is high above the mean height of its cell, so its air stays near the free air. Stull (2017), p. 690, gives a depth of 200 m to 4 km for the boundary layer, the air that feels the direct effects of the surface. `z_s = 1,000 m` is tuned to the checks of the Earth preset. The project found no published source for the form of the exponential decrease. The snow cover of a cell is the mean of the snow cover of its bands. The snow cover of a band comes from the formula of Roesch et al. (2001) for the coarse cells of a climate model, with `S` in kg/m² and the standard deviation `σ_z` of the heights of the land in the band, in m:

```
f = 0.95 tanh(0.1 S) √(S / (S + 0.15 σ_z))
```

Rough terrain thus has less snow cover than flat terrain with the same snow. The formula is Eq. 4 of Essery (2006), p. 132, with `S` in kg/m². Räisänen et al. (2014), Eq. 3, p. 3039, give the same formula with the snow in m of water and a small number `ε` in the denominator, with no value. The model has no `ε`, because a cell with no snow has no snow cover. The canopy of the section "Vegetation" hides the snow.

The precipitation `P` on land and on sea ice comes from the water cycle of tier 2. A cell keeps at most 1,000 kg/m² of snow, so that the state stays bounded. The section "Heat capacity" gives the growth and the melt of sea ice.

With these values, the Earth preset gives a yearly sea-level mean of 15.3 °C, a pole-to-equator difference of 39.7 °C, and an OLR of 238.2 W/m². North, Cahalan, and Coakley (1981) give 14.9 °C and 42 °C. On a belt of land along the equator, peaks of 5,000 m are free of snow and peaks of 6,000 m are under snow all year. Rabatel et al. (2013) put the equilibrium line of tropical glaciers near 4,900 to 5,400 m.

The view shows the ice and snow cover at the resolution of the terrain. Snow and ice that come from a coarse field and then get interpolated gain no detail, so the fine cover comes from the fine temperature of the section "Lapse rate". A texel has the cover

```
f(x) = clamp(1/2 − (T(x) − T*(x)) / ΔT, 0, 1)
```

with `T(x)` its fine temperature and `ΔT = 2 K`. A cell with partial cover has a threshold `T*`: the value that makes the mean of `f` over the texels of the kind of the cell equal to the cover of the cell. The threshold comes from at most 16 texels of the cell, by bisection. A cell with no cover gives only a bound: `T*` is below its coldest texel. A cell with full cover gives a bound the other way: `T*` is above its warmest texel.

A texel takes the estimate `T*(x)` from the B-spline over the cells with partial cover, among the cells of its kind. Each cell with no cover or full cover takes that estimate within its bound, and the B-spline over all these cells gives `T*(x)`. If no cell with partial cover is near, the texel takes the B-spline of the covers of the cells, 0 or 1. A peak in cells with no cover thus has no cover, and an island in the sea takes the cover of the sea. The cover of a cell goes to its coldest texels: the snow of a land cell to its peaks, and the sea ice of a sea cell to its cold side. The mean of the fine cover over a cell agrees with the cover of the cell within a few hundredths. The project found no published source for this rule.

Sources: Budyko (1969), Spiegel, Menou, and Scharf (2008), Donohoe and Battisti (2011), Stull (2017), Reeh (1991), Calov and Greve (2005), Essery (2006), Räisänen et al. (2014), Séférian et al. (2018), Briegleb et al. (2004).

### Lapse rate

The model computes `T` at sea level. The air at the height `z` of a cell is colder by the lapse rate `Γ` of the free air.

```
T_a(z) = T − Γ z
Γ_dry = g / c_p
```

`Γ` is between the moist lapse rate and `Γ_dry`. It is 6.5 K per km in the Earth preset, the lapse rate of the troposphere in the standard atmosphere (Stull 2017, p. 12), and it scales with `g` on other planets. The outgoing infrared of a cell comes from `T_a(z)`.

The surface air temperature, 2 m above the ground, is between the ground and the air, from the logarithmic profile of the surface layer:

```
T_2m = T_g + w (T_a − T_g)
w = ln((z_2 + z_0m) / z_0h) / ln((z_n + z_0m) / z_0h)
```

This is Eq. 3.88 of ECMWF (2021), p. 51, with a neutral profile. `z_2` is 2 m, and `z_n` is the height of the air. Tier 1 has no roughness lengths, so `w = 0.55` is tuned to the checks of the Earth preset. Over sea ice, the floes and the open water each give a surface air temperature, weighted by their shares. ECMWF (2021) interpolates the dry static energy on this profile. Thus, in the core, `T_a` is the temperature of the lowest level brought down to the ground along the dry adiabat, `T_a + g z_n / c_p`. The humidity 2 m above a tile follows the same profile, `q_2m = q_a + (1 − w) E / c`, with the evaporation `E = c β (q_s − q_a)` and the exchange `c` of the tile. A high plateau absorbs sunlight on its ground, so its ground and its surface air are warmer than the free air at the same height.

The view, the readouts, and the export show the temperature at the resolution of the terrain. On the Earth, a cell of the grid of 32 is about 300 km wide, and the terrain has many more texels than the grid. A texel takes the temperature at sea level from a cubic B-spline over the 4 by 4 cells around it, less `Γ` times its height:

```
T_sl,c = T_c + Γ z_c
T(x) = Σ_c w_c(x) T_sl,c − Γ z(x)
```

`T_c` is the surface air temperature of cell `c` at its mean height `z_c`. `z(x)` is the height of the texel above the sea level, and a sea texel has the height 0. `w_c` is the weight of the uniform cubic B-spline at the center of cell `c`, on the cube face, and the weights add up to 1. The CHELSA climatology of Karger et al. (2017) uses this method: the temperature at sea level comes from a coarse field, and a lapse rate takes it to the height of the fine terrain. This source is not yet checked against its full text.

A land texel uses only the land cells of the 16 cells, and a sea texel uses only the sea cells. The weights of those cells are scaled to a sum of 1, so a coast has no band of mixed temperatures. If the cells of the kind of the texel have less than 5 % of the weight, the mean over all 16 cells gives the rest, in proportion.

Sources: Stull (2017), ECMWF (2021), Karger et al. (2017).

### Constants of tier 1

Each constant of tier 1 has a source, is a physical constant, or is tuned. The values are those of the Earth preset.

| Constant | Value | Origin |
| --- | --- | --- |
| Reference surface pressure `p_0` | 101,325 Pa | Physical constant |
| `c_p`, `L_v`, `L_f` | 1,004 J/(kg K), 2.5 × 10⁶ J/kg, 3.34 × 10⁵ J/kg | Physical constants |
| Density and heat capacity of sea water | 1,025 kg/m³, 3,990 J/(kg K) | Physical constants |
| Density and conductivity of sea ice | 917 kg/m³, 2.0 W/(m K) | Briegleb et al. (2004), p. 65 |
| Density and conductivity of snow on sea ice | 330 kg/m³, 0.31 W/(m K) | Briegleb et al. (2004), p. 65 |
| Depth of snow that covers half of the floes | 0.02 m | Briegleb et al. (2004), Eq. 34, p. 20 |
| Freezing point of sea water `T_f` | 271.35 K | Physical constant |
| Depth of the mixed layer `H_mix` | 50 m | Popp and Eggl (2017), p. 10 |
| Heat capacity of the ground `ρ_s c_s H_soil` | 2.1 × 10⁶ J/(m³ K) × 2 m | Allen et al. (1998), chapter 3, Eqs. 41 to 43 |
| Smallest thickness in the conduction through ice | 0.05 m | Numerical limit, so that thin ice does not conduct without bound |
| Relative humidity `RH` | 0.8 | Armour et al. (2019), p. 4 of the revised manuscript |
| `τ_0`, `k_H2O`, `q_ref` | 0.276, 0.25, 0.001 | Tuned to an OLR of 239 W/m² at 288 K |
| `k_CO2`, `k_CH4` | 5.35 / 110, 1.14 / 110 | Myhre et al. (1998) |
| Exponent of the pressure `n` | 2 | Robinson and Catling (2012), Eq. 6, p. 3 |
| `D_0`, `G_0` | 0.88 × 10⁶ m²/s, 6.3 × 10⁻⁶ K/m | Tuned to the checks of the Earth preset |
| Exponent of the gradient in `D` | 2.6 | Tuned to the energy budget of the north polar cap of Serreze et al. (2007) |
| Largest factor of `D` from a slow rotation | 100 | Numerical limit |
| `ρ c_p C_H \|U\|`, `β` | 13.7 W/(m² K), 0.25 | Tuned to the checks of the Earth preset |
| Weight of the air in the surface air temperature `w` | 0.55 | Tuned to the checks of the Earth preset |
| `h_0`, `A_max` | 1.48 m, 0.89 | Tuned to the sea-ice extent of the checks |
| `K_o` | 2.6 × 10³ m²/s | Roach et al. (2018), the global mean at the surface |
| Surface albedos | Table of "Snow, ice, and albedo feedback" | Séférian et al. (2018), Dickinson et al. (1993), Briegleb et al. (2004) |
| `R_0`, `A_0` | 0.264, 0.25 | Tuned to the checks of the Earth preset |
| `T_s` | 1 °C | Jennings et al. (2018) |
| `σ` | 4.5 K | Tuned to the snow line of the belt of land along the equator |
| `DDF_snow` | 3 mm/(K day) | Reeh (1991) |
| Most snow of a band | 1,000 kg/m² | Numerical limit, so that the state stays bounded |
| `Γ` | 6.5 K/km | Stull (2017), p. 12 |
| `T_0`, `R_d` | 288.15 K, 287.053 J/(kg K) | Stull (2017), Eq. 1.17, p. 12 |
| Depth of the air that the ground warms `z_s` | 1,000 m | Tuned to the checks of the Earth preset, within 200 m to 4 km of Stull (2017), p. 690 |

The constants marked as tuned to the checks were tuned together, by a search of several hundred runs, against the checks of the Earth preset. Two checks of the Earth preset miss their first targets in tier 1: the seasonal range over land, and the extent of the Arctic sea ice in September. The largest errors are the winters of the east coasts of Asia and North America, which the cold winds from the continents set, the seasonal range of dry land, and the summer of the Arctic, which its clouds shade. Tier 2 adds the winds, the humidity, and the clouds, so these targets apply from phase 3.

### Time step

Each step is one linearized backward Euler step of the energy balance of all cells together, so a step of any length is stable. The unknown is the change `δT` of each cell.

```
(C / Δt + dOLR/dT) δT − ∇·(K ∇(h′ δT)) = S (1 − α) − OLR + ∇·(K ∇h)
```

`h′ = dh/dT`, and `K = p_s D / g`. The albedo is from the start of the step. The balance of the ground and of the surface of the floes of each cell is linearized in the same way and solved for each cell, so its change folds into the diagonal and the right side of the system of the air. The system thus has one unknown for each cell. The Laplacian is a sparse matrix with 13 entries for each cell, equal to the operator of the section "Grid and operators".

A geometric multigrid solves the system in V-cycles, from `δT = 0`, to a relative residual of 10⁻⁸. A V-cycle smooths the error on the grid, moves the residual to a coarser grid, solves for the error there, and adds the interpolated error back. The parts of the method are these:

- The grids halve the face size down to 4 cells. A coarse cell is a block of 2 by 2 fine cells, because the grid has equal angles.
- Each grid has its own 13-entry Laplacian. The diagonal, `h′`, and the residual of a coarse cell are the means of its four fine cells, weighted by area.
- The interpolation to a fine cell is bilinear: 9/16 of its coarse cell, 3/16 of each of the two coarse neighbors on its side, and 1/16 of the diagonal cell. At a corner of the cube, the three cells there give 1/2, 1/4, and 1/4.
- Two Jacobi sweeps with the weight 0.8 smooth the error before and after the coarse correction.
- The operator is not symmetric, so BiCGSTAB with a Jacobi preconditioner solves the coarsest grid.

A solve takes 9 to 11 V-cycles from `n = 32` to `n = 128`. BiCGSTAB with a Jacobi preconditioner alone needs about twice the iterations for each doubling of `n`. The slowest part of the error is at the face edges, where the Laplacian has its largest error.

The GPU step solves the same system in f32, because Metal has no f64. f32 does not reach a relative residual of 10⁻⁸, so the solve on the GPU stops at a relative residual of 10⁻⁵. It also stops after 12 V-cycles, or when a V-cycle decreases the residual by less than 10 %. BiCGSTAB on the coarsest grid stops at a relative residual of 10⁻⁴, or after 200 iterations. A solve on the GPU takes 4 to 7 V-cycles from `n = 16` to `n = 128`. The step applies the Laplacian to `h − c_p · 273.15 K`, which has the Laplacian of `h`, because f32 keeps fewer digits of a large value.

Metal compiles the shaders with fast math, which assumes that no value is infinite or not a number. Thus the GPU step keeps the argument of `tanh` in the snow cover at most 10, and the base of the power in the diffusivity above 0.

Sources: Briggs, Henson, and McCormick (2000), Trottenberg, Oosterlee, and Schüller (2001), van der Vorst (1992).

### Tidal heating

A moon on an eccentric orbit flexes the planet. The model spreads the tidal heat of the planet evenly over its surface.

```
Ė = (21/2) (k_2 / Q) G m² R⁵ n e² / a⁶
F_tide = Ė / (4π R²)
```

`m`, `n`, `e`, and `a` are the mass, the mean motion, the eccentricity, and the semimajor axis of the moon. `R` is the radius of the planet, `k_2` is its Love number, and `Q` is its tidal quality factor.

Source: Murray and Dermott (1999).

## Tier 2: circulation and water

The grids from 64 have the core of the section "The dynamical core" and the column physics. Grid 32 has the preview, a statistical-dynamical air. The sections "Surface pressure and winds", "Regimes of rotation", "Eddies of the zonal model", "Humidity and evaporation", "Precipitation", and the first part of "Clouds" describe the preview. The other sections of tier 2 serve both.

### Surface pressure and winds

The model gives the pressure and the wind at the surface from the temperature, with no equations of motion. The sea-level pressure has a part from the cells of the circulation and a part from the temperature. A warm area has low pressure, as in the boundary layer model of Lindzen and Nigam (1987).

```
p = p_s + p_cell(φ) − κ (T − T_ref) − mean
κ = ρ_a g H_bl / T_0
```

`T` is the surface air temperature, brought to sea level with the lapse rate, and `H_bl = 1.5 km` is the depth of the boundary layer. `κ` is about 0.6 hPa for each kelvin on the Earth. `T_ref` is the zonal mean of `T`. `mean` makes the mean of the pressure over the sphere equal to `p_s`, at the start of each month. A warm continent in summer thus gets a low, and a cold continent in winter gets a high. These lows and highs give the monsoons.

The edge of the Hadley cell follows Held and Hou (1980).

```
φ_H = sqrt((5/3) Ro_T)
Ro_T = g H_t Δ_h / (Ω a)²
Δ_h = (T_eq − T_pole) / T_eq
```

`H_t` is the height of the tropopause, 15 km on the Earth. It scales with the scale height of the air, `R T_0 / g`, with `T_0` the global mean of `T`. `Δ_h` is the fractional difference of the temperature from the equator to the poles: `T_eq` is the mean of `T` within 10° of the equator, and `T_pole` is the mean poleward of 70°. `Ω` is the rotation rate of the planet, and `a` is its radius. On the Earth, `Δ_h` is about 0.15, and `φ_H` is about 22°.

The rising branch is at the latitude `φ_e` of the highest mean temperature in each sector of 10° of longitude, as Lindzen and Hou (1988) describe for the zonal mean. A 1-2-1 filter smooths `φ_e` over the sectors. `φ_e` is at most the tilt, and at most 30°. Over a continent in summer, the rising branch thus moves far from the equator, and the monsoon flows toward it. Each node of the profile moves toward the pole of the rising branch by `φ_e (1 − |φ| / 90°)`. `p_cell` is a cosine between its nodes in each hemisphere.

| Node | Latitude | Pressure |
| --- | --- | --- |
| Rising branch | `φ_e` | `−0.25 A` |
| Subtropical high | `φ_H` | `A` |
| Subpolar low | `φ_F = (φ_H + 90°) / 2` | `−1.2 A` |
| Polar high | 90° | `0.3 A` |

The amplitude is `A = c_A p_s Δ_h`, with `c_A = 0.03`. This gives about 5 hPa on the Earth.

The surface wind is a balance of the pressure force, the Coriolis force, and a linear friction.

```
f k × u = −∇p / ρ_a − r u
u = (−r ∇p + f k × ∇p) / (ρ_a (r² + f²))
```

`f = 2Ω sin φ` is the Coriolis parameter, `ρ_a = p_s / (R T)` is the density of the air, and `r` is the friction rate: `1.5 × 10⁻⁵ s⁻¹` over the sea, and twice that over land. Near the equator, `f` is small, and the wind flows down the pressure gradient, toward the rising branch. The Coriolis force turns it to the west, so it makes the trade winds. Between the subtropical high and the subpolar low, the wind is close to geostrophic and blows from the west.

The model gives the pressure and the wind at each step. `T_ref`, `φ_e`, `Δ_h`, and `mean` come from the mean surface air temperature of the month before. In the first month, they come from the start of the run.

Sources: Lindzen and Nigam (1987), Held and Hou (1980), Lindzen and Hou (1988), Holton and Hakim (2013).

### Regimes of rotation

The thermal Rossby number `Ro_T` of the section above chooses the regime of the circulation.

| Regime | Condition | Pressure |
| --- | --- | --- |
| Fast rotator | `φ_H < 60°`, so `Ro_T < 0.66` | `p_cell` with three cells in each hemisphere. `T_ref` is the zonal mean. |
| Slow rotator | `φ_H ≥ 60°` | One cell in each hemisphere: `p_cell` is `−A` at `φ_e` and `A` at the poles. `T_ref` is the zonal mean. |
| Tidally locked | The sidereal day is the orbital period, within 1 % | No `p_cell`. `T_ref` is the mean over the sphere. |

A fast rotator has Hadley cells, trade winds, and westerlies. A slow rotator has one Hadley cell from the equator to each pole, and the surface wind blows toward the rising branch. A tidally locked world has a day-night regime. The air rises over the point under the star, and near the surface, it flows toward that point from the night side. The temperature of tier 1 already has the day side and the night side, so the low over the point under the star comes from the term of the temperature.

Sources: Showman et al. (2013), Merlis and Schneider (2010), Pierrehumbert (2011), Yang, Cowan, and Abbot (2013).

### Eddies of the zonal model

The zonal model of the air has two layers on bands of 2°. The eddies of the middle latitudes act on it through two forces. Both come from the interface `h2e` that the temperature asks for, once in each step.

```
L_R = min(sqrt(g' H / 4) / |f|, 0.33 a)
ĥ   = h2e smoothed with a Gaussian of width 1.4 L_R
D   = 3 d₀ (L₄₅ / L₄₅,E) min(f₄₅ / |f|, 1.6)
F_s = D f ∂y ĥ
G   = |F_s|
P   = G − B
E₂  = F_s / h₂ + P / H,     E₁ = −F_s / h₁ + P / H
```

`L_R` is the deformation radius, `a` is the radius of the planet, `d₀` is the diffusivity of moist static energy on the Earth, `f₄₅` is the Coriolis parameter of the planet at 45°, and `L₄₅` and `L₄₅,E` are `L_R` at 45° on the planet and on the Earth. An eddy diffusivity is a mixing length times an eddy velocity, and the mixing length is near `L_R` (Stone 1972; Held and Larichev 1996). So `D` grows as `1/f` up to a bound, and it does not depend on the mass of the air. The thermal wind, which sets the eddy velocity, enters through `∂y ĥ`. The eddies feel the slope of the interface over `L_R`.

`F_s` is the form stress. It moves momentum from the upper layer to the lower layer, and its sum over the column is 0 (Gent and McWilliams 1990).

`P` is the sum over the column of the eddy flux of potential vorticity. In the residual-mean form, it is the convergence of the eddy flux of momentum, and in a steady state it equals the stress at the surface (Green 1970; Vallis 2017). The eddies make wave activity `G` where they grow. The Rossby waves carry it away and break near their critical latitudes, mostly toward the equator (Held 1975; Held 2000). `B` puts the wave activity of each band at a distance of `3.5 L_R`, with a Gaussian of half that width: 0.8 toward the equator, at most 0.8 of the way, and 0.2 toward the pole. The waves break on their own side of the equator, so `B` stays in the hemisphere of the source. The weights keep `Σ cos²φ B = Σ cos²φ G` in each hemisphere, so the eddies conserve the angular momentum of each hemisphere. Momentum thus converges where the eddies grow, which gives the westerlies, and diverges in the subtropics, which gives the trade winds.

The upper layer has no drag. The drag of the lower layer is `(1/4 days)(1 + 3 l)`, with `l` the share of land. The drag of Held and Suarez (1994) is 1/day at the surface and 0 above σ = 0.7, which is about 1/3 days over the lower half of the air. The drag on a column, `ρ_s C_D |v| u`, over its mass, `p_s / g`, does not depend on `p_s`. The interface relaxes in `5 days (p_s / p₀)`, and at least in `H / (1 m/s)`, the time in which convective plumes of about 1 m/s cross the layers (Stull 1988). The interface is `H/2 + 0.4 H tanh(x / 0.4 H)` with `x = −s (T − ⟨T⟩)`, so that it stays between the ground and the lid. The damped mode bounds its interface in the same way.

The north wind at 10 m carries the Eulerian mean flux of the lower layer in the boundary layer: `v_10 = (v₂ h₂ + F_s / f) / (0.15 H)`. The east wind at 10 m is `c_s u₂`, with `c_s = 0.8`, because the wind slows in the surface layer (Stull 1988). `v₂` is the residual wind, and `F_s / f = D ∂y ĥ` is the eddy flux of the depth with the sign reversed, so the surface flow of the Ferrel cell is poleward. Equatorward of the bound of the mixing length, this flux falls to 0 with `|f|`, as the form stress does. `0.15 H` is 1.5 km on the Earth.

The damped mode, which gives the wind and the pressure that vary with longitude, is solved with restarted GMRES (Saad and Schultz 1986), with one V-cycle as the preconditioner, to a relative residual of 10⁻⁶. Its pressure at the ground is `ρ g′ η / 2`: under a rigid lid with no flow of the whole column, a rise `η` of the interface changes the pressure at the ground by `ρ g′ η h₁ / H`.

Sources: Gent and McWilliams (1990), Green (1970), Held (1975), Held (2000), Held and Larichev (1996), Held and Suarez (1994), Saad and Schultz (1986), Stone (1972), Stull (1988), Vallis (2017).

### Humidity and evaporation

The air of each cell has the specific humidity `q`, in kg/kg. The column of air above a cell holds the water `C q`, in kg/m²:

```
C = ρ_a H_q m(z)
ρ_a = p_s / (R_d T_0)
```

`H_q = 2,000 m` is the scale height of water vapor. Hartmann (2016) gives about 2 km. `ρ_a` is the density of the air at sea level, the same in all cells. `m(z)` is the share of the mass of the air above the mean height `z` of the cell, from the section "Snow, ice, and albedo feedback". A high cell thus holds less water above it. The column of a cell does not change in time, so the water of the air is conserved. On the Earth, `C q` is 24 kg/m² at sea level with `q = 0.01`.

The winds carry the humidity, and the eddies mix it:

```
C ∂q/∂t = −∇·(ρ_a H_t m_e q u) + C K ∇²q + E − P
```

`u` is the surface wind of the step. `H_t = 820 m` is the depth of the air that the surface wind moves. The return flow above that air carries less water, so `H_t` is less than `H_q`. `H_t` is tuned to the runoff of the land of the Earth preset. `m_e` is the smaller `m` of the two cells of an edge. Only the air above both cells crosses the edge, so a plateau takes less water from the low ground beside it. `K` is the diffusivity of moist static energy of each hemisphere, from the section "Transport of moist static energy".

The transport is a first-order upwind step in flux form, so the water is conserved. The convergence of the wind brings water to a cell. The sub-steps keep the outflow of each cell in one sub-step at most all of its water, with the mean wind of the month before. A sub-step never takes more than the water of a cell.

The diffusion is an implicit step of `∂q/∂t = K ∇²q`. The multigrid of the energy balance solves it in 3 V-cycles, from no change. The solve finds the change of one step, so 3 V-cycles are sufficient. This step does not keep the water exactly, because the column `C` differs between cells. After the step, one factor on `q` in all cells gives back the water of the air before the step.

Over the open water of a sea cell, the evaporation follows the bulk formula:

```
E = ρ_a C_E f_h sqrt(|u|² + w_g²) (1 − a) (q_s(T) − q)
```

`C_E = 1.3 × 10⁻³` is the bulk transfer coefficient of water vapor. DeCosmo et al. (1996) give a mean of 1.2 × 10⁻³ over the sea, with a spread of about 25 %. `w_g = 5 m/s` is the gust speed of the section "Ocean currents". `a` is the share of the cell under sea ice, and `T` is the temperature of the open water. `f_h` is the factor of the Humidity setting of the Air card: 0.5 for Drier, 1 for Earth-like, and 1.5 for Wetter. `f_h` multiplies `C_E`, so a wetter world evaporates more and rains more.

The ground of a land cell evaporates with the latent heat formula of tier 1, from the section "Energy balance of a cell":

```
E = (k_g / c_p) f_h β β_W (q_s(T_g) − q)
```

`k_g = ρ c_p C_H |U|` is the exchange constant of tier 1, and `β` is the wetness of tier 1. `β_W` is the wetness of the soil bucket of the section "Soil water and runoff". `T_g` is the temperature of the ground. The energy balance of the ground uses the same `β β_W` in its latent heat, with the fixed relative humidity of tier 1. The water of the ground thus agrees with its energy. The moist static energy and the water vapor of the optical depth keep the fixed relative humidity of tier 1.

The step takes the evaporation implicitly, so that a long step stays stable:

```
q' = (q + Δt a_E q_s − Δt P / C) / (1 + Δt a_E)
```

`a_E` is the factor of `q_s − q` in `E`, over `C`, so `E = C a_E (q_s − q')`. Over land, `E` takes at most the water of the bucket and the rain and the melt of the step. A negative `E` is dew.

Sources: Manabe (1969), DeCosmo et al. (1996), Hartmann (2016).

### Precipitation

Water falls when the air saturates, and where the wind climbs a slope:

```
P = min(C q / Δt, P_sat + P_oro)
P_sat = max(0, q − RH_P q_s(T_a)) (1 − exp(−Δt / τ_P)) C / Δt
P_oro = max(0, c_oro ρ_a q u·∇z_s)
```

`T_a` is the free air at the mean height of the cell, so high ground saturates sooner. `τ_P = 2 h` is the time scale of rain. A step of the Earth is about a day, so nearly all the water above `RH_P q_s` falls in one step. `RH_P = 0.81` is tuned to the global mean precipitation of 2.7 mm/day of GPCP (Adler et al. 2018). The Earth preset gives 2.5 mm/day.

`P_oro` is the upslope source of the linear theory of Smith and Barstad (2004), `C_w u·∇h`, with `C_w = ρ_ref q_s Γ_m / γ`. The model takes `Γ_m / γ = 1` and the humidity `q` of the column in place of `q_s`, so `c_oro = 1`. `z_s` is the mean height of the cells. Its gradient is the least-squares gradient of the grid. The model leaves out the delay of the fall of the water. The air that leaves the slope has lost its water, so a rain shadow forms on the far side.

The precipitation of a step comes from `q` at the start of the step. The rain of a step takes at most the water of the column.

Sources: Smith and Barstad (2004), Roe (2005), Adler et al. (2018).

### Rain and snow

The share of the precipitation that falls as snow is the share of the normal spread of the temperature below `T_s = 1 °C`, as in the section "Snow, ice, and albedo feedback":

```
P_snow = P (1/2) erfc((T − T_s) / (√2 σ))
```

On land, `T` is the surface air of each band of height, so each band gets its own snow. Over the sea, `T` is the surface air over the floes or over the open water. The rest falls as rain. A dry plateau thus gets less snow than a wet slope.

The water vapor decreases with height with the scale height `H_q`. A high band thus has less water above it than a low band. Each band of a land cell gets the share `s_k` of the precipitation of the cell:

```
s_k = exp(−Δz_k / H_q) / mean_j(exp(−Δz_j / H_q))
```

`Δz_k` is the height of band `k` above the mean height of the cell. The mean of `s_k` is 1, so the water of the cell is conserved. Roe (2005) describes the decrease of orographic precipitation above the height where the air loses its water. A wet peak of the tropics thus gets less snow than the low ground below it gets rain.

Sources: Jennings et al. (2018), Roe (2005).

### Soil water and runoff

Each land cell has a bucket of soil water `W`, in kg/m², with the field capacity `W_fc = 150 kg/m²`:

```
dW/dt = P_rain + M + S_spill − E
β_W = min(1, W / (0.75 W_fc))
R = max(0, W − W_fc) / Δt
```

`M` is the melt of the snow of the bands. `S_spill` is the snow above the most that a band keeps, 1,000 kg/m². `R` is the runoff, and the bucket keeps at most `W_fc`. A new run starts with half of the field capacity in each bucket, with no plants, and with air at the relative humidity of tier 1.

Source: Manabe (1969).

### Vegetation

Each land cell has a leaf area index `L`, which follows its soil water and its temperature. It also has a canopy `L_c`, which follows `L` over a year:

```
L* = L_max g(T) β_W
g(T) = clamp((T − T_min) / (T_max − T_min), 0, 1)
L' = L + (L* − L) (1 − exp(−Δt / τ_L))
L_c' = L_c + (L' − L_c) (1 − exp(−Δt / τ_c))
```

`g` is the temperature part of the growing season index of Jolly, Nemani, and Running (2005). It is a ramp from `T_min = −2 °C` to `T_max = 5 °C`. Jolly et al. use the daily minimum temperature, and the model uses the mean surface air temperature of the step. The model leaves out the parts of the index for the length of the day and for the dryness of the air. `L_max = 6` is the largest leaf area index of the trees of BATS (Dickinson et al. 1993, Table 2, p. 21). `τ_L = 21 days`, and `τ_c = 365 days`.

The vegetation cover is the share of the ground under leaves. It comes from the extinction of light in a canopy of Monsi and Saeki (1953):

```
f_veg = 1 − exp(−0.5 L)
```

Trees hide the snow. The snow of a land cell lies under the canopy, with the sky view factor of ECHAM5 that Räisänen et al. (2014) give:

```
α_snow,b' = SVF α_snow,b + (1 − SVF) α_can,b
SVF = exp(−L_c)
```

`α_can` is 0.05 in the visible band and 0.23 in the near-infrared band. These are the albedos of the evergreen needleleaf trees of BATS (Dickinson et al. 1993, Table 2, p. 21). The canopy keeps its branches in winter, so the snow uses `L_c` and not `L`. The albedo of snow-free land does not change.

Sources: Monsi and Saeki (1953), Dickinson et al. (1993), Jolly, Nemani, and Running (2005), Räisänen et al. (2014).

### Ocean currents

The wind stress drives the currents.

```
τ_w = ρ_a C_D sqrt(|u|² + w_g²) u
(r_e + f k×) M_E = τ_w / ρ_w
∇ · (r_o ∇ψ) + β_R ∂ψ/∂x = k · ∇ × τ_w / ρ_w
```

`C_D = 1.3 × 10⁻³` is the drag coefficient of Large and Pond (1981). `u` is the mean wind of a month, and the gust speed `w_g = 5 m/s` adds the stress of the winds about that mean. `M_E` is the Ekman transport, in m²/s. The linear drag `r_e = 10⁻⁵ s⁻¹` of Codron (2012, Sect. 5.1) limits it near the equator, where `f` is small. There, `M_E` turns toward the direction of the stress.

`ψ` is the streamfunction of the transport of the upper ocean, in m³/s, so the northward transport is `∂ψ/∂x`. Far from the coasts, the equation is the Sverdrup balance `β_R V = k · ∇ × τ_w / ρ_w`. `β_R = 2Ω cos φ / a` is the change of `f` with latitude. The friction `r_o` of Stommel (1948) makes the currents strong at the western edge of each basin, in a layer of width `δ = r_o / β_R`.

`r_o` is the bottom friction of the model of the circumpolar current of Gill (1968): his eddy viscosity `A` of 0.1 m²/s, as the friction `sqrt(A f / 2) / H` of a bottom Ekman layer. With `f` at 60° S, this is `6.3 × 10⁻⁷ s⁻¹ × 4000 m / H`. `H` is the depth of the sea at each edge of the grid of the gyres: the mean depth of the sea of the shallower cell, or of the sea cell on a coast. `H` is at least the depth of the bottom Ekman layer `sqrt(2 A / f)`, 40 m. A shallow strait, such as the Bering Strait, thus holds back the flow between two landmasses, and a shelf sea has weak gyres. With central differences, a layer narrower than half a cell oscillates (a cell Péclet number above 2, Patankar 1980). So `r_o` is at least `2Ω Δx / (2a)`, with `Δx` the mean width of a cell of the grid of the gyres. On the grid of 128 of the core, this limit is `8.9 × 10⁻⁷ s⁻¹`, and the layer is about 40 km wide at the equator.

Each landmass is an island with its own constant `ψ`, except the largest, which has `ψ = 0`. Two land cells that touch at a corner belong to one landmass, because the advection carries no water through a corner. The constant of an island comes from the circulation of the momentum equation around its coast (Pedlosky et al. 1997, Eq. 2.2). The pressure must be single-valued, so in a steady state the friction balances the wind around the coast:

```
∮ r_o ∂ψ/∂n ds = ∮ τ_w · t ds / ρ_w
```

The term of `f` drops out on the coast, because no water flows through it. The island rule of Godfrey (1989) is this condition in the limit of a thin western boundary layer. In the model, an island is one unknown, and its row is the sum of the rows of its cells times their areas. Water thus flows around Antarctica, and through the passages between the continents. A world with no land has no gyres.

The model solves the equation on a grid of 128 cells on each face for the core at 64 and finer, and on the grid of the model below 64. A cell of a coarser grid is sea if at least half of the cells of the model in it are sea. A cell of a finer grid takes the land and the stress of the cell of the model that holds it. BiCGSTAB (the biconjugate gradient method, stabilized) with a Jacobi preconditioner solves it to a relative residual of 10⁻⁶, from the `ψ` of the month before. The solve uses the mean wind of each month, at the end of the month. The currents of a month drive the heat of the next month. The transport through each edge of a cell of the model is `ψ` at the start of the edge minus `ψ` at its end, as on the C grid of Arakawa and Lamb (1977). The transports of a cell thus sum to 0, and a western boundary current narrower than a cell keeps its full transport. `ψ` at a corner is the mean of the cells of the gyres near it, with weights that fall to 0 at the distance of one cell of the gyres. A corner on a coast takes the `ψ` of its land, so no water flows through a coast. Both cells of an edge use the same `ψ` at its corners. On a grid of the model that is finer than the grid of the gyres, each landmass of the model takes the `ψ` of the island that most of its cells fall in, or the local `ψ` at one of its cells if no land of the gyres is under it. The upwind step thus keeps the heat exactly.

The surface current is the current at 15 m, the depth of the drogues of the drifters of the Global Drifter Program. It is the geostrophic current, uniform over the thermocline as in a reduced-gravity model of the upper ocean (Vallis 2017), plus the Ekman current at 15 m of Ralph and Niiler (1999). The geostrophic current of a cell comes from the normal speed of its four edges, `u_g = Σ (F_e / (L_e H_c)) n_e / 2`, with `F_e` the transport through the edge, `L_e` its length, and `n_e` its outward normal.

```
u_o = u_g + β_D sqrt(|τ_w| / ρ_w) / sqrt(f_e) R(θ_e) τ̂_w
f_e = sqrt(f² + r_e²)
θ_e = θ_D |f| / f_e
```

`H_c = 500 m` is the depth of the thermocline. `β_D = 0.065 s^-1/2` and `θ_D = 55°` are the fit of Ralph and Niiler (1999) to drogued drifters. `R(θ)` turns the direction of the stress `τ̂_w` by `θ` to the right in the north and to the left in the south. Near the equator, the drag `r_e` of the Ekman transport limits the speed, and the current turns toward the stress.

The gyres carry the heat of the mixed layer. A gyre moves the warm water of the whole thermocline, so the transport of heat uses the full transport of the gyre.

The Ekman transport also carries heat, with the 2-layer scheme of Codron (2012, Sect. 2.3). Below the mixed layer, a deep layer of `H_d = 350 m` has its own temperature `T_d`. Codron gives 150 to 350 m for this layer, and 350 m is the upper end of that range. The Ekman flow in the mixed layer carries the temperature `T` of its upstream cell. Its return flow in the deep layer runs the other way and carries `T_d` of its upstream cell. The divergence of the Ekman transport of a cell is a vertical flow `W`. Where the transport diverges, deep water rises into the mixed layer with its `T_d`. Where it converges, mixed-layer water sinks into the deep layer with its `T`. A cell under ice gives the water at `T_f`, the freezing point of sea water, and the heat that reaches it melts the ice. After the step, a deep layer that is warmer than the mixed layer mixes with it, the convective adjustment of Codron (2012, Sect. 2.3). Under ice, the heat of a deep layer above `T_f` melts the ice. Each term of the step is a rate times the difference of an upstream temperature and the own temperature, so no cell gets warmer than its sources, also next to a coast, and each flux leaves one cell and enters another, so the step keeps the heat. A new run starts the deep layer at `(2 T + T_f) / 3`, the temperature of the return flow of the 1.5-layer scheme of Codron (2012, Eq. 4) with `α = 2/3`.

The advection is an upwind step, in sub-steps that keep the Courant number at most 1, with at most 128 sub-steps. Water that flows in from a cell under ice is at the freezing point. Heat that flows into a cell under ice melts the ice from below.

Sources: Ekman (1905), Sverdrup (1947), Stommel (1948), Gill (1968), Arakawa and Lamb (1977), Large and Pond (1981), Patankar (1980), Godfrey (1989), Pedlosky et al. (1997), Ralph and Niiler (1999), Codron (2012), Vallis (2017).

### Drift of the sea ice

In the core, the sea ice moves with the wind in free drift. The drift velocity is a share of the wind of the lowest level of the core, turned to the right in the north and to the left in the south.

```
u_ice = a R(∓θ) u_wind
```

Thorndike and Colony (1982) fit the drift of the Arctic ice to the geostrophic wind. Their factor is 0.8 % in fall, winter, and spring and 1.1 % in summer, and the angle is 5° in winter and 18° in summer, to the right of the wind. The model uses `a = 0.008` and `θ = 18°`, inside these ranges, as Brunette et al. (2022, Sect. 1) cite them. The wind of the lowest level stands for the geostrophic wind. In the Antarctic, the ice turns 10° to 20° to the left of the wind (Kimura 2004, Fig. 3).

Compact ice resists convergence but not divergence, as in the cavitating fluid of Flato and Hibler (1992). The model applies this as a limit: the ice that flows into a cell fills at most the room below `A_max` that the cell has after the outflow that its neighbors take. A neighbor can refuse a part of that outflow, so the room comes from passes, one for each cell of half a face of the grid and at least 8. A compact pack thus drifts freely over the same distance on each grid. The first pass counts no outflow, and each next pass counts the outflow that the neighbors took in the pass before. The take grows from pass to pass, so the share of a cell never goes above `A_max`, and compact ice cannot pile up against a coast. A cell sends at most its own ice in one step. An upwind step on the edges of the cells moves the share `A`, the volume `h`, the mass of the snow, and the temperature of the surface of the floes, so the volume and the snow are kept. Ice that drifts into open water above `T_f` takes the heat of the water, which melts it from below. If the heat of the water above `T_f` melts all the ice and the snow of the cell, they melt at once in the step of the drift, and the water stays open. Without this rule, the upwind step leaves a film of ice ahead of a pack, and each cell under a film counts as frozen in the transport of the heat of the sea.

Sources: Thorndike and Colony (1982), Brunette et al. (2022), Kimura (2004), Flato and Hibler (1992).

### Clouds

The cloud cover follows the relative humidity and the vertical motion, after Slingo (1987):

```
c = max(c_RH, c_conv)
c_RH = clamp((RH − RH_c) / (1 − RH_c), 0, 1)²
RH_c = RH_c0 − 0.1 tanh(w / 0.01 m/s)
w = u·∇z_s − H_bl ∇·u
c_conv = clamp(0.245 + 0.125 ln P, 0, 0.8)
```

`RH = q / q_s(T_a)` is the relative humidity of the column. `w` is the vertical speed at the top of the boundary layer. It comes from the climb of the wind over the slope and from the convergence of the wind in the boundary layer, of depth `H_bl = 1.5 km`. `P` is the precipitation of the step in mm/day, and `c_conv` is the convective cloud of Slingo. Rain keeps the relative humidity of the column below `RH_P`. `RH_c0 = 0.25` is thus lower than the critical humidity of a layer of Slingo. It is tuned to a cloud cover near the 0.66 of ERA5. The Earth preset gives a mean cloud cover of 0.59.

The clouds change the reflection of the air and the optical depth at each step:

```
R = m(z) R_clear + (R_0 − R_clear) c / c_0
τ = τ_tier1 + Δτ_c (c − c_0)
```

`R_0 = 0.264` is the reflection at sea level at the cloud cover `c_0 = 0.6`. `R_clear = 0.107` is the reflection of clear air at sea level, and `Δτ_c = 0.59`. Clear air reflects in proportion to its mass `m(z)` above the cell, as in the section "Snow, ice, and albedo feedback". The clouds of a cell are above its ground, so their part of `R` does not follow `m(z)`. The clear and cloudy values are tuned to the checks of the Earth preset. From a clear sky to the cloud cover `c_0`, the longwave cloud effect is about 110 W/m² × `Δτ_c c_0`, or 40 W/m². The shortwave cloud effect is about −50 W/m². CERES gives about 28 W/m² and −47 W/m² (Loeb et al. 2018). The window of the surface infrared does not change with the clouds.

Sources: Slingo (1987), Donohoe and Battisti (2011), Loeb et al. (2018).

### Radiation of the air column

The longwave of the air has three bands. The window band is 833 to 1250 cm⁻¹ (8 to 12 µm), less the ozone band. Its share of the Planck emission is `f_w(T) = ∫ π B_ν dν / σT⁴`, which a Gauss-Legendre quadrature of 6 points gives within 0.2 % at 200 K to 330 K (Abramowitz and Stegun 1964, Table 25.4). The source of the band is `f_w σT⁴`, and the source of the other band is `(1 − f_w) σT⁴`. Each band has the two-stream solution of its optical depth, with the exact transmissivity of each layer and a source that is linear in `τ`, limited by a slope limiter.

```
window:      dτ_w = D κ q (p_v / p_v,ref) exp(0.02 (260 − T)) dp / g
other band:  dτ = (a μ + b q) dp / p_s
```

The window has the water vapor continuum of Williams (2025), Eq. 6 and Eqs. 7 to 9: `κ = 0.004` m²/kg at 260 K, the scaling with the vapor pressure `p_v` after Mlawer et al. (1997), and `D = 1.5`. `p_v,ref` is the saturation vapor pressure at 260 K, 223.85 Pa; the paper does not state it, and this is our reading. The lines of water vapor add less than 0.2 W/m² in the window, so the band has none of them.

The ozone band of 980 to 1100 cm⁻¹ is a third band, which the window gives up. Its share of the emission is the Planck integral over the band, as for the window. It has the continuum of the window and the ozone. The flux transmittance of the ozone is a sum of three terms, each with its own solve:

```
T = Σ a_i exp(−k_i ∫ (p / 25 hPa)^m_i du)
a = (0.5887, 0.3239, 0.0863),  k = (0.168, 2.513, 33.59) per cm NTP,  m = (0.483, 0.559, 0.189)
```

`u` is the ozone path of the profile of the shortwave, in cm NTP. The terms are our fit to the table of the band in Chou et al. (2001), Sect. 4.2 and Table 8, at 250 K. The table is in the code of the scheme (the Goddard longwave of WRF), not in the report. The fit has an RMS error of 0.005 over 1 to 316 hPa and 10⁻⁶ to 1 cm NTP. The table is of the flux, so the diffusivity is in `k_i`. In a warm state of the Earth preset, the ozone band lowers the clear-sky OLR by about 8 W/m². Kiehl and Trenberth (1997) give 10 W/m² for the clear-sky greenhouse effect of ozone. The other band is the gray scheme of Byrne and O'Gorman (2013) with their `a = 0.8678` and `b = 1997.9`. `μ` scales `a` with the dry optical depth of the world (our own construction). The join of the two schemes in two bands is our own construction. The clouds have the same optical depth in both bands. The optical depth of a cloudy layer comes from the cloud water of CCM3 (Kiehl et al. 1998, Eqs. 3, 4, 6, 7, 13 to 15):

```
ρ = ρ_0 exp(−z / h),  h = 700 m · ln(1 + W)
CWP = ρ Δz
τ_cl = D κ CWP,  ε = 1 − exp(−τ_cl)
κ = κ_l (1 − f_ice) + κ_i f_ice,  κ_i = 0.005 + 1 / r_ei
```

`W` is the column water vapor in kg/m², `z` is the height of the middle of the layer above the ground, and `D = 1.66`. CCM3 has `ρ_0 = 0.21 g/m³`. With it, the mean in-cloud water path of the Earth preset is about 100 g/m², and ISCCP gives 65 g/m² (Rossow and Schiffer 1999, Table 4). The model has `ρ_0 = 0.11 g/m³`, which scales the profile of CCM3 to the water path of ISCCP. `κ_l = 0.090361 m²/g`, so `D κ_l = 0.15`. `f_ice` is 0 above −10 °C, 1 below −30 °C, and linear between. `r_ei` in µm is 10 above the pressure share 0.4 and rises linearly to 30 at the top. With the `ρ_0` of CCM3, a cloud of 1 km at the ground of the Earth is black, and a cloud of 1.5 km at 10 km has `ε` of 0.3 to 0.6. The ground emits in the two bands with the window share of the temperature of its mean `T⁴`.

For the Earth column of the tests (288 K, 6.5 K/km up to 11 km, relative humidity 0.95 below `σ = 0.5` and falling to 0 at the top, 280 ppm CO2), the clear-sky OLR is 269 W/m² and the downward flux at the ground is 308 W/m². The feedback at fixed relative humidity is 2.1 W/m²/K at 280 K to 288 K and 0.8 W/m²/K at 300 K to 310 K, as the window closes. A gray band alone cannot give the OLR and the downward flux at the ground together.

The clouds reflect the shortwave with the same cloud water. The optical depth of a cloudy layer is that of the drops of the effective radius `r_e` (Stephens 1978), and the clouds of the column reflect as one layer with the mean in-cloud optical depth of the cover `C`:

```
τ_k = 3 CWP_k / (2 ρ r_e),   r_e = 14 µm (liquid),  r_ei (ice, ρ of ice 0.917 g/cm³)
τ_c = Σ c_k τ_k / C
R_cl = x / (1 + x),  x = 0.75 (1 − g) χ τ_c,  g = 0.85,  χ = 0.7
R = R_clear + R_cl C
```

`R_cl` is the two-stream reflectance of a layer that does not absorb, for diffuse light (Sagan and Pollack 1967, as in NASA TM 83901, Sect. 2.7). `τ_c` keeps the water of the column. The liquid radius is the 14 µm of CAM3 over the sea, near the mean of 14.9 µm of MODIS over the sea (King et al. 2013). `χ = 0.7` is the reduction of the optical depth of clouds that are not uniform (Cahalan et al. 1994), as in the model of ECMWF (Tiedtke 1996). The absorption of the clouds, `a_cl C`, does not change.

`R_clear` has the Rayleigh albedo of the clear sky of Lacis and Hansen (1974), Eq. 41, `0.28 / (1 + 6.43 μ_0)` of the whole flux of the Sun, or 0.066 at `μ_0 = 0.5`. Rayleigh scattering acts below about 0.9 µm, so the visible band has all of it: 0.136 in the visible band, which has 0.488 of the flux of the Sun. The aerosols add 0.016 to `R_clear` in both bands. That is about −5.3 W/m² of 340 W/m², the clear-sky effect of the aerosols at the top of the air of Yu et al. (2006): −5.5 W/m² over the sea and −4.9 W/m² over land. `R_clear` is thus 0.152 in the visible band and 0.016 in the infrared band.

The shortwave of the clear air is the absorption of water vapor of Lacis and Hansen (1974), as in NASA TM 83901, Sect. 2.4, Eq. 2.4.1:

```
A(y) = 2.9 y / ((1 + 141.5 y)^0.635 + 5.925 y)
y = ∫ q (p / p_0) (T_0 / T)^0.5 dp / g,   p_0 = 101325 Pa,   T_0 = 273 K
```

`y` is in cm of water, along the slant path of the direct beam with the magnification `M = 35 / sqrt(1224 μ_0² + 1)`. The column gets the flux of the mean day, so `μ_0 = 0.5`. The beam that the ground and the clouds reflect goes up through the path from its reflector with the factor 1.66. `p_0` and `T_0` of the scaling are our choice. The infrared band of the Sun takes the water absorption. The visible band, which here is all light below 0.7 µm, takes the ozone absorption of Lacis and Hansen (1974), as in NASA TM 83901, Sect. 2.3, with `x` the ozone path in cm NTP along the slant:

```
A(x) = 0.02118 x / (1 + 0.042 x + 0.000323 x²) + 1.08173 x / (1 + 138.57 x)^0.805 + 0.0658 x / (1 + (103.63 x)³)
```

The beam that the ground and the clouds reflect goes up through the ozone with the factor 1.9. The ozone above the height `z` is the profile of Green (1964), `u(z) = a (1 + e^(−b/c)) / (1 + e^((z − b)/c))`, with `a = 0.3` cm, `b = 20` km, `c = 5` km, and `z = H ln(p_0 / p)` with `H = 7.3` km. The values of `a`, `b`, `c`, and `H` are our choice. Every world has this Earth-like ozone column for now. O2 and CO2 do not absorb. The clear Earth column absorbs 60 to 85 W/m² at 340 W/m² and `μ_0 = 0.5` (test bounds); Wild et al. (2019) give 73 W/m² for clear sky. In a single column at rest, with convection, the top layer (0 to 10 hPa) reaches 217 to 242 K with the ozone and 190 to 204 K without it; the longwave cooling of the gray band balances the ozone heating of 3 to 5 K/day.

Sources: Byrne and O'Gorman (2013), Williams (2025), Mlawer et al. (1997), Chou et al. (2001), Kiehl and Trenberth (1997), Lacis and Hansen (1974), NASA TM 83901, Wild et al. (2019), Abramowitz and Stegun (1964), Kiehl et al. (1998), Rossow and Schiffer (1999), Stephens (1978), Sagan and Pollack (1967), Cahalan et al. (1994), Tiedtke (1996), King et al. (2013), Yu et al. (2006).

### Rivers

The runoff of the model flows down the flow network of `vale-terrain`. The flow network has the resolution of the terrain, with at most 512 cells on each face. Its sea is below the sea level of the world. Each cell of the flow network takes the runoff of the model cell that holds its center, over its share of the area of that cell. The flow of a cell, in m³/s, is its own water plus the flow of the cells that drain into it, and at least 0.

A cell of the depression mask holds a lake. A depression is a pit that the flood of the flow network fills. Its lake loses the evaporation of open water, from the monthly means of the temperature, the humidity, and the wind:

```
E_lake = ρ_a C_E f_h sqrt(|u|² + w_g²) (q_s(T) − q)
```

A basin that loses more than its inflow ends its rivers there. The app gets the rivers from the monthly runoff, so the world file does not keep them. The width of a river follows its discharge.

### Derived values

The app derives these values from the monthly means:

| Value | Equation | Source |
| --- | --- | --- |
| Relative humidity | `q / q_s(T)` | Bolton (1980) for `q_s` |
| Dew point | `T_d = 243.5 x / (17.67 − x)` °C, with `x = ln(e / 611.2 Pa)` and `e = q p_s / 0.622` | The inverse of the saturation pressure of Bolton (1980) |
| Wet-bulb temperature | The fit of Stull (2011), in °C and % | Stull (2011) |
| Potential evapotranspiration | `16 (L / 12) (N / 30) (10 T / I)^a` mm for each month, and `−415.85 + 32.24 T − 0.43 T²` above 26.5 °C | Thornthwaite (1948), Willmott, Rowe, and Mintz (1985) |
| Aridity index | The yearly precipitation over the yearly potential evapotranspiration | UNEP (1992) |

`L` is the hours of daylight, and `N` is the days of the month. `I` is the heat index of the year, and `a` is the cubic function of `I` of Thornthwaite. The fit of Stull holds from 5 % to 99 % of relative humidity and from −20 °C to 50 °C.

### Constants of the water cycle

| Constant | Value | Origin |
| --- | --- | --- |
| `H_q` | 2,000 m | Hartmann (2016) |
| `H_t` | 820 m | Tuned to the runoff and the precipitation of the Earth preset |
| `C_E`, `w_g` | 1.3 × 10⁻³, 5 m/s | Within the spread of DeCosmo et al. (1996), and the gust speed of "Ocean currents" |
| `f_h` | 0.5, 1, 1.5 | The Humidity setting |
| `W_fc`, share of `W_fc` for a wet soil | 150 kg/m², 0.75 | Manabe (1969) |
| `τ_P` | 2 h | Shorter than a step, so the excess falls in one step |
| `RH_P` | 0.81 | Tuned to the 2.7 mm/day of GPCP (Adler et al. 2018) and to the checks |
| `c_oro` | 1 | Smith and Barstad (2004), with `Γ_m / γ = 1` |
| `RH_c0` | 0.25 | Tuned to the cloud cover of ERA5 |
| Change of `RH_c` with `w`, scale of `w` | 0.1, 0.01 m/s | After Slingo (1987) |
| `H_bl` | 1.5 km | The boundary layer of "Surface pressure and winds" |
| `c_conv` | `0.245 + 0.125 ln P`, at most 0.8 | Slingo (1987) |
| `c_0`, `R_clear`, `Δτ_c` | 0.6, 0.107, 0.59 | Tuned to the checks of the Earth preset |
| `T_min`, `T_max` | −2 °C, 5 °C | Jolly, Nemani, and Running (2005) |
| `L_max` | 6 | The trees of BATS, Dickinson et al. (1993), Table 2, p. 21 |
| `τ_L`, `τ_c` | 21 days, 365 days | Tuned to the season of the leaves |
| Extinction of light in leaves | 0.5 | Monsi and Saeki (1953) |
| `α_can` | 0.05, 0.23 | Evergreen needleleaf trees of BATS, Dickinson et al. (1993), Table 2, p. 21 |

`R_0`, `β`, `H_t`, `RH_P`, `RH_c0`, `R_clear`, and `Δτ_c` were tuned together, by a search of about 300 runs, against the checks of the Earth preset. The Earth preset gives a global mean precipitation of 2.5 mm/day and a mean cloud cover of 0.59.

### Köppen-Geiger classes

The classes are the 30 classes of the maps of Beck et al. (2023), with their thresholds exactly. Beck et al. adapt them from Peel, Finlayson, and McMahon (2007). The Earth preset compares its classes with those maps, so `isotherm-classify` must give the same class as Beck et al. for the same monthly temperature and precipitation.

The variables come from the twelve monthly means. Temperatures are in °C, and precipitation is in mm per month, or mm per year for `MAP`.

| Variable | Meaning |
| --- | --- |
| `MAT` | Mean yearly temperature |
| `T_hot`, `T_cold` | Temperature of the warmest month and of the coldest month |
| `T_mon10` | Number of months with a temperature above 10 °C |
| `MAP` | Yearly precipitation |
| `P_dry` | Precipitation of the driest month |
| `P_sdry`, `P_swet` | Precipitation of the driest month and of the wettest month in summer |
| `P_wdry`, `P_wwet` | Precipitation of the driest month and of the wettest month in winter |

Summer is the warmer of the two six-month periods April to September and October to March. Winter is the colder one. If the two have the same mean temperature, summer is April to September. On another planet, the twelve months of the model year take the place of the calendar months, with the same split.

```
P_th = 2 MAT       if more than 70 % of MAP falls in winter
P_th = 2 MAT + 28  if more than 70 % of MAP falls in summer
P_th = 2 MAT + 14  otherwise
```

| Class | Criterion |
| --- | --- |
| B, arid | `MAP < 10 P_th` |
| BW, desert | B and `MAP < 5 P_th` |
| BS, steppe | B and `MAP ≥ 5 P_th` |
| third letter h, hot | B and `MAT ≥ 18` |
| third letter k, cold | B and `MAT < 18` |
| A, tropical | Not B and `T_cold ≥ 18` |
| Af, rainforest | A and `P_dry ≥ 60` |
| Am, monsoon | A, not Af, and `P_dry ≥ 100 − MAP/25` |
| Aw, savannah | A, not Af, and `P_dry < 100 − MAP/25` |
| C, temperate | Not B, `T_hot > 10`, and `0 < T_cold < 18` |
| D, cold | Not B, `T_hot > 10`, and `T_cold ≤ 0` |
| second letter s, dry summer | C or D, `P_sdry < 40`, and `P_sdry < P_wwet/3` |
| second letter w, dry winter | C or D, and `P_wdry < P_swet/10` |
| second letter f, no dry season | C or D, not s, and not w |
| s and w both hold | w if summer has more precipitation than winter, else s |
| third letter a, hot summer | C or D, and `T_hot ≥ 22` |
| third letter b, warm summer | C or D, not a, and `T_mon10 ≥ 4` |
| third letter c, cold summer, in C | C, not a or b, and `1 ≤ T_mon10 < 4` |
| third letter d, very cold winter | D, not a or b, and `T_cold < −38` |
| third letter c, cold summer, in D | D, not a, b, or d |
| E, polar | Not B and `T_hot ≤ 10` |
| ET, tundra | E and `T_hot > 0` |
| EF, frost | E and `T_hot ≤ 0` |

The layer of the classes can also show As, tropical with a dry summer, which Beck et al. include in Aw. A cell that would be Aw is As if `P_sdry < P_wdry`. The score counts As as Aw.

Sources: Beck et al. (2023), Peel, Finlayson, and McMahon (2007).

### Surface layer of the core

The flux of each tile to the lowest level of the core uses the bulk formula `F = ρ C |V| Δ`, with the bulk Richardson number `Ri` of the lowest level and a speed of at least 1 m/s. In unstable air, `C` is the neutral coefficient `κ² / ln²(z_a / z_0)` of Frierson et al. (2006). In stable air, `C` has the stable functions of Viterbo et al. (1999), with `b = 5` and `d = 1`, as the IFS documentation CY25r1 (ECMWF 2003, Part IV, Eqs. 3.32 and 3.33) gives them:

```text
C_M = C_N / (1 + 2 b Ri / sqrt(1 + d Ri))    momentum
C_H = C_N / (1 + 2 b Ri sqrt(1 + d Ri))      heat and water
```

The lowest level of the core is about 150 to 200 m above the ground, so its bulk Richardson number over winter sea ice and snow is often above 1. A function with a cutoff then stops the exchange, and the surface cools without a limit. Beljaars (2012) gives this run-away cooling as the reason for the long tail of these functions, and he reports that the change to them reduced the winter cold bias of the ECMWF model.

Sources: Frierson et al. (2006), Viterbo et al. (1999), ECMWF (2003), Beljaars (2012).

### Vertical diffusion of the free air

Above the boundary layer, the air column mixes momentum, dry static energy, and humidity with the diffusivity of Holtslag and Boville (1993), as in CCM3 (Kiehl et al. 1998). At each interface between two levels:

```text
K = l² |∂V/∂z| F(Ri)
F(Ri) = 1 / (1 + 10 Ri (1 + 8 Ri))    Ri > 0
F(Ri) = sqrt(1 − 18 Ri)               Ri ≤ 0
Ri = (g/θ_v) (∂θ_v/∂z) / |∂V/∂z|²
```

`V` is the horizontal wind, `θ_v` is the virtual potential temperature, and the gradients are finite differences between the two levels. The mixing length `l` follows `1/l = 1/(κ z) + 1/λ`, with `κ = 0.4` and `λ = 30 m`, and `z` is the height of the interface above the ground. The boundary layer keeps its own K-profile. At every interface, the model uses the larger of the boundary-layer K and this K, as CCM3 does. The mixing damps a wind that changes sign between adjacent levels. Without it, an inertial instability at the equator grows at the scale of one level.

Sources: Holtslag and Boville (1993), Kiehl et al. (1998).

### The dynamical core

The grids from 64 have a free atmosphere: the hydrostatic primitive equations on the cube sphere. The sections of the preview ("Surface pressure and winds", "Regimes of rotation", "Eddies of the zonal model", "Humidity and evaporation", "Precipitation", and the first part of "Clouds") do not apply to it.

The horizontal grid is a C-grid with the covariant wind at the edges of the cells and the mass at the cell centers. The core has 16 cells on each face. The model grid gives the surface to the core as block means, and a spline brings the means of the core down to the cells of the model. The vertical coordinate has 16 hybrid levels with the half levels `A + B p_s`, `B = η^s` and `s = 1.3`. The vertical terms are the energy and angular momentum conserving terms of Simmons and Burridge (1981). The top level has `α = ln 2`. The pressure gradient has the reference profile removed (Simmons and Chen 1991).

The rain goes down to the model cells with no steps at the edges of the blocks. The spline of a coefficient `a_c` of each core cell `c` gives the rain of a model cell, at least 0. The coefficients start at the rain `P_c` of the core. Each of 8 passes adds `P_c − r̄_c` to `a_c`, with the area-weighted mean `r̄_c` of the rain of the block of `c`. The passes undo most of the smoothing of the spline, so each block has about the water of its core cell. A dry block next to a wet block gets a negative coefficient, and the rain at 0 keeps the dry block dry. One global factor then makes the total of the rain over the model cells equal to the total of the core. The passes are a Jacobi iteration for the coefficients whose spline has the block means of the core. The project found no published source for this use.

The Coriolis and vorticity term of an edge is the potential vorticity times the tangential mass flux, `Σ w_ee′ (q_e + q_e′)/2 F_e′`, over the six other edges of the two cells of the edge. `q_e` is the mean of the potential vorticity at the two vertices of an edge, and `F_e′` is the normal mass flux. The weights `w` start from the mean of the two cell vectors that a least-squares fit makes from the normal fluxes. The core keeps the antisymmetric part of these weights in the inner product `Σ l d`, with `l` the length of an edge and `d` the distance between its cells. A least-squares change of smallest norm that keeps the weights antisymmetric makes the term exact for a uniform flux. With antisymmetric weights and a symmetric potential vorticity, the term does no work (Thuburn et al. 2009; Ringler et al. 2010). Without this property, the term makes energy at the grid scale, most where the equivalent depth is small, which is in the modes of a short vertical scale.

The time step is of the third order: Adams–Bashforth for the slow terms, and the scheme AI2* of Durran and Blossey (2012) for the gravity waves. The gravity waves are the linear part about a resting isothermal atmosphere. A Helmholtz problem for each vertical mode gives the implicit part. The step follows the largest wind, with a safety of 0.7 on the limit of the scheme. The physics runs about every 30 minutes, and its tendencies act as constants in the steps of the core inside it.

The humidity moves with the mass fluxes of the core. The transport is of the third order in time (Shu and Osher 1988), with a limiter that keeps the mass of the tracer positive (Zalesak 1979; Skamarock 2006). The humidity moves once in each group of core steps, with the mean mass fluxes of the group. A group has the core steps of one block of physics, and at most 4. The CPU and the GPU use the same groups.

A `∇⁴` hyperdiffusion damps the wind and the temperature. Its coefficient is `ν₄ = (a Δ)⁴ / (64 τ₄)`, with the mean distance `Δ` between the edges in radians, the radius `a`, and `τ₄ = 7200 s`, the e-folding time of the shortest wave. The damping of the divergence is 2.5 times stronger. The kinetic energy that the damping removes heats the air. The top level has a sponge: a damping of its wind with the time of one sidereal day, at most 10⁷ s, and at least 4 time steps. `τ₄`, the factor 2.5, and the sponge are our choice.

The core passes the tests of Held and Suarez (1994), which gives two jets at 43.5° of 33.8 and 33.0 m/s, and of Jablonowski and Williamson (2006) for a steady flow and a wave.

Sources: Simmons and Burridge (1981), Simmons and Chen (1991), Thuburn et al. (2009), Ringler et al. (2010), Durran and Blossey (2012), Shu and Osher (1988), Zalesak (1979), Skamarock (2006), Held and Suarez (1994), Jablonowski and Williamson (2006).

### Convection, condensation, and dry adjustment

The convection is the simplified Betts–Miller scheme of Frierson (2007). The parcel of the lowest level rises dry to its condensation level, and then along the pseudo-adiabat where `c_p T + L_v q_s + Φ` is constant. The level of zero buoyancy, with the virtual temperature, is the top of the convection. From the ground to the top, the temperature and the humidity relax to the reference profile with the time `τ = 7200 s`:

```
ΔT = −(T − T_ref) Δt/τ
Δq = −(q − q_ref) Δt/τ,  q_ref = RH q_s(T_ref),  RH = 0.8
```

`RH = 0.8` is inside the range of reference humidities of Frierson (2007).

If both precipitations, `P_T = (c_p/L_v) Σ ΔT m` and `P_q = −Σ Δq m`, are positive, the convection is deep, and a constant shift of `T_ref` makes them equal. If `P_q ≤ 0`, the shallow scheme of Frierson scales `q_ref` and shifts `T_ref` so that both net tendencies are 0, and no rain falls. If `P_T ≤ 0`, there is no convection.

The large-scale condensation removes the supersaturation of each level from the top, with the saturation of Bolton (1980) and the step `δq = (q − q_s) / (1 + (L_v/c_p) ∂q_s/∂T)`. The rain falls to the ground at once.

The dry adjustment of Manabe, Smagorinsky, and Strickler (1965) mixes each pair of neighboring levels with `θ` that decreases upward to one `θ` that keeps `∫ c_p T dp` of the pair. The humidity and the wind mix with the mass of the levels, and the kinetic energy that this removes heats the pair. The sweeps repeat until no pair is unstable. The aquaplanet test of Frierson et al. (2006) has no dry adjustment, as in their model.

Sources: Frierson (2007), Frierson, Held, and Zurita-Gotor (2006), Manabe, Smagorinsky, and Strickler (1965), Bolton (1980).

### Clouds of the core and their overlap

Each level has three kinds of cloud. The cloud of a level is the largest of them.

```
layer:       c = clamp((RH − 0.9) / 0.1, 0, 1)²           troposphere only
convective:  c = clamp(0.245 + 0.125 ln P, 0, 0.8)         from the base to the top of the convection
stratus:     c = f_w clamp(0.057 LTS − 0.5573, 0, 1)       one level near 0.85 p_s
```

`P` is the convective rain in mm/day, `f_w` is the share of open water in the cell, and `LTS` is the potential temperature at `0.7 p_s` minus that of the lowest level. The layer cloud and the convective cloud are those of Slingo (1987), and the stratus is the fit of Klein and Hartmann (1993). The critical humidity 0.9 of the layer cloud is the value of CCM3 (`RH_min` of the code `cldfrc` of CCM3, tuned in that model), so that the cloud fraction and the cloud water of the radiation come from the same model. The troposphere starts at the level above the lowest layer over `0.3 p_s` where the lapse rate drops below 2 K/km. The levels of the stratus and the troposphere are our choice.

The clouds overlap at most in adjacent layers and at random between groups of layers that clear layers separate (Geleyn and Hollingsworth 1979). The cover of the column is

```
C = 1 − Π_k (1 − max(c_k, c_{k−1})) / (1 − c_{k−1})
```

In the longwave, two streams run through the column, the clear stream and the cloudy stream. At the interface between a layer with the cloud fraction `a` and the next with `b`, the cloudy stream keeps the part `min(a, b)/a` in the cloud, and the clear stream gives the part `(b − min(a, b))/(1 − a)` to the cloud of the next layer. The sum of the streams does not change. The cover of the shortwave is the same `C`, so the longwave and the shortwave see the same overlap.

Sources: Slingo (1987), Klein and Hartmann (1993), Geleyn and Hollingsworth (1979), Kiehl et al. (1998).

### Turbulent orographic form drag

Small hills that the grid does not resolve drag the low wind. The model uses the parametrization of Beljaars, Brown, and Wood (2004). The one-dimensional spectrum of the terrain is

```
F(k) = a1 k^n1                         k0 < k < k1
F(k) = a1 k1^(n1 − n2) k^n2            k > k1
n1 = −1.9, n2 = −2.8, k0 = 6.28·10⁻⁴ m⁻¹, k1 = 3·10⁻³ m⁻¹
```

with `k = 2π/λ`. The variance of the filtered terrain is `σ_flt² = a1 I_H k_flt^n1`, with `I_H = 0.00102` and `k_flt = 3.5·10⁻⁴ m⁻¹`. The variance integral starts below `k0`. Only the stress starts at `k0`. The acceleration of the wind `V` at the height `z` is

```
dV/dt = −α β C_md C_corr · 2.109 exp(−(z/1500 m)^1.5) a2 z^−1.2 |V| V
a2 = a1 k1^(n1 − n2),  α = 12,  β = 1,  C_md = 0.005,  C_corr = 0.6
```

The paper takes `a1` from the standard deviation of the filtered terrain of each grid box. The model gets `a1` in another way. This is our own construction. The terrain of the world has a fixed texel, and the spectrum gives the mean squared difference of two heights a lag `Δ` apart:

```
D(Δ) = ⟨(h(x + Δ) − h(x))²⟩ = a1 G(Δ),  G(Δ) = 2 ∫ F₁(k) (1 − cos kΔ) dk
```

`F₁` is the spectrum with `a1 = 1`. The model takes `D` from the mean squared difference of the heights of adjacent texels in a cell, with the sea at sea level, and it sets `a1 = D / G(Δ)` with `Δ` the texel size. A difference at one lag does not see scales much larger than the lag, so a regional slope or a coast adds little. The mean `a1` over the land of the Earth is 0.82 at each grid, and the filtered standard deviation is 85 m in the Alps and 11 m in the Great Plains. The texels average the small scales, so the drag of mountains is lower than in the paper.

Sources: Beljaars, Brown, and Wood (2004).

### Stability of a run

A run is stable when the least-squares slope of its last 8 yearly means of the global temperature is below 0.02 K per year. The limit and the length of the fit are our choice.

## Values of the cards

### Habitable zone

The Orbit card shows the habitable zone of the star. Its inner edge is the limit of the recent Venus, and its outer edge is the limit of the early Mars. Each edge has an effective flux `S_eff`, as a share of the flux of the Earth, and a distance `d` in AU.

```
S_eff = S_eff,⊙ + a T⋆ + b T⋆² + c T⋆³ + d T⋆⁴
d = sqrt((L / L_⊙) / S_eff)
```

`T⋆ = T_eff − 5780 K`, and the model clamps `T_eff` to the range of the fit, 2,600 K to 7,200 K. The coefficients are in Table 1 of Kopparapu et al. (2014), for a planet of one Earth mass.

| Edge | S_eff,⊙ | a | b | c | d |
| --- | --- | --- | --- | --- | --- |
| Recent Venus | 1.776 | 2.136 × 10⁻⁴ | 2.533 × 10⁻⁸ | −1.332 × 10⁻¹¹ | −3.097 × 10⁻¹⁵ |
| Early Mars | 0.32 | 5.547 × 10⁻⁵ | 1.526 × 10⁻⁹ | −2.874 × 10⁻¹² | −5.011 × 10⁻¹⁶ |

The Sun gets 0.75 AU and 1.77 AU, the values of Kopparapu et al. (2013).

Sources: Kopparapu et al. (2013), Kopparapu et al. (2014).

### Greenhouse warming

The Air card shows the greenhouse warming: the mean surface temperature `T_s` under the gray atmosphere less the temperature `T_e` of the same planet with no air. Both use the mean flux over the orbit and the planetary albedo of the Earth, `α = 0.30`.

```
F = L (1 − α) / (16 π a² sqrt(1 − e²))
T_e = (F / σ)^(1/4)
σ T_s⁴ / (1 + 3τ(T_s)/4) = F
```

`τ(T_s)` is the optical depth of the section "Gray atmosphere", with the specific humidity at `T_s`. `T_s` is the lowest root above `T_e`. If no root is below 700 K, the water vapor feedback runs away, and the card shows no value. The Earth gets `T_e = 255 K` and a warming of 33 K, the values of Pierrehumbert (2010), Section 3.1.

Sources: Pierrehumbert (2010).

## Observations for the checks

The checks of the Earth preset compare its outputs with these data sets. `docs/isotherm/DESIGN.md` lists the checks under "Correctness". Each data set other than the values of North, Cahalan, and Coakley (1981) gives the means of 1991 to 2020.

| Data set | License | Outputs |
| --- | --- | --- |
| Köppen-Geiger maps of Beck et al. (2023), and the monthly temperature and precipitation that the maps come from | CC BY 4.0 | Climate classes, and the surface air temperature and the precipitation over land |
| ERA5 monthly averaged data on single levels (Copernicus Climate Change Service, 2019), described in Hersbach et al. (2020), from the copy of NSF NCAR (European Centre for Medium-Range Weather Forecasts, 2019) | CC BY 4.0 | Surface air temperature over the sea, sea ice, sea-level pressure, 10 m wind, total cloud cover, sea surface temperature, 2 m dew point, snowfall, soil water, runoff |
| GPCP monthly precipitation, version 2.3 (Adler et al., 2017), described in Adler et al. (2018) | CC0 | Precipitation over the sea |
| Hourly drifter data of the NOAA Global Drifter Program, version 2.01 (Elipot et al., 2022), described in Elipot et al. (2016) | Public domain | Ocean currents |
| ETOPO 2022 at 60 arc seconds (NOAA National Centers for Environmental Information, 2022) | Public domain | The mean height of the land points of the 1° climatology of Beck et al. |
| Zonal mean sea-level temperature of the northern hemisphere, North, Cahalan, and Coakley (1981), Table 1 | Published values | The pole-to-equator difference of tier 1 |

`scripts/isotherm-data/observations.sh N` averages the data sets onto the cells of the grid of N cells on each face, by area, and writes the reference file `earth-N.bin`. The files of 32 and 64 are in `crates/isotherm-sim/data/observations`. The files of 128 and 256 are in `target/isotherm-data/reference`, and the repository does not hold them. The variable `ISOTHERM_REFERENCE_DIR` sets the folder of all four. Each grid has its own last values, in `last-N.txt` in the folder of the crate. A run with `ISOTHERM_UPDATE_LAST=1` writes its values to that file.

A cell is land if the climatology of Beck et al. covers half of its area or more. Otherwise it is sea if the ERA5 land-sea mask gives sea for half of its area or more. Otherwise it is neither. A field has a value where its data set covers the cell:

| Field | Land cells | Sea cells | Other cells |
| --- | --- | --- | --- |
| Surface air temperature | Beck et al. | ERA5 2 m temperature over the sea | None |
| Precipitation | Beck et al. | GPCP | None |
| Sea-level pressure, 10 m wind, total cloud cover, 2 m dew point, snowfall | ERA5 | ERA5 | ERA5 |
| Sea surface temperature | None | ERA5 | None |
| Soil water, runoff | ERA5 over its land | None | None |
| Surface current, yearly mean | None | Drogued drifters: the mean of the monthly means, in a cell with at least 6 months of 24 or more hourly values | None |

The reference file also holds the class of each cell in the map of Beck et al., by the majority of its area, and the sea-ice extent of each month: the area of the sea cells whose mean ERA5 sea-ice cover is 15 % or more. The global mean is the ERA5 2 m temperature over the whole sphere.

A reference file starts with the 8 bytes `ISOREF01`. One zlib stream follows, with these parts:

1. A 32-bit length in little-endian order, and a header of that length in UTF-8. Its lines are the attribution, which starts with `#`, `face_size N`, `global_mean_c`, `ice_extent_north_km2` and `ice_extent_south_km2` with 12 values each, and one line `field KEY UNIT PERIODS SCALE OFFSET` for each field.
2. The kind of each cell, one byte: 0 neither, 1 land, 2 sea.
3. The class of each cell in the map of Beck et al., one byte: 0 none, or the index of Beck et al. from 1 to 30.
4. For each field and each of its 12 months, or its one year: one 16-bit value `q` for each cell, with the value `OFFSET + SCALE q`. The value −32768 is no data. A plane stores the difference of each value from the value before it, with the first value after 0, as the low bytes of all cells and then the high bytes.

The cells are in the order of the grid of the model: face, then row, then column.

The checks use the cells of the grid of the run. Land is land in the model and in the observations, without the cells south of 60° S. Sea is sea in the model and in the observations. Each check weights the cells by their area. Each output with a reference has the RMS error of the monthly values of each cell, over land and over the sea where both apply. The wind and the current compare as vectors. The model dew point comes from its humidity and its sea-level pressure.

The soil water of ERA5 is the volumetric water of its four layers, weighted by their depths of 7, 21, 72, and 189 cm. The check scales it to the bucket of the model as `W = θ W_fc / θ_fc`, with `W_fc = 150 kg/m²` and `θ_fc = 0.35 m³/m³`. The soil water and the runoff of ERA5 come from a land model, so their checks are approximate, and they have no target.

The precipitation over land has a mean bias, model minus observations, in each of these boxes:

| Region | Latitude | Longitude |
| --- | --- | --- |
| Sahara | 15° N to 30° N | 15° W to 35° E |
| Arabia | 15° N to 30° N | 35° E to 60° E |
| Australian interior | 30° S to 20° S | 120° E to 145° E |
| Amazon | 10° S to 5° N | 75° W to 50° W |
| Indian monsoon | 8° N to 28° N | 70° E to 90° E |
| Dry middle latitudes of Asia | 35° N to 50° N | 55° E to 110° E |

The diagnosis of a run gives the error of each output in these boxes and in the boxes above. A land box counts only land cells, and a sea box counts only sea cells. A box with a height counts only the cells whose land has that mean height or more in the model.

| Region | Kind | Latitude | Longitude | Height |
| --- | --- | --- | --- | --- |
| Tibetan plateau | Land | 27° N to 40° N | 75° E to 105° E | 3000 m |
| Andes | Land | 45° S to 10° N | 80° W to 60° W | 1500 m |
| Rockies | Land | 30° N to 60° N | 125° W to 100° W | 1500 m |
| Greenland | Land | 60° N to 84° N | 75° W to 10° W | |
| Siberia | Land | 50° N to 75° N | 60° E to 140° E | |
| Canada | Land | 50° N to 70° N | 130° W to 60° W | |
| Eastern North America | Land | 25° N to 50° N | 100° W to 65° W | |
| Europe | Land | 35° N to 60° N | 10° W to 40° E | |
| Sahel | Land | 10° N to 18° N | 15° W to 35° E | |
| Eastern China | Land | 22° N to 42° N | 105° E to 122° E | |
| Congo | Land | 5° S to 5° N | 10° E to 30° E | |
| Southern Africa | Land | 35° S to 15° S | 12° E to 35° E | |
| North Atlantic | Sea | 30° N to 60° N | 60° W to 10° W | |
| Gulf Stream | Sea | 33° N to 45° N | 75° W to 50° W | |
| Kuroshio | Sea | 28° N to 40° N | 125° E to 155° E | |
| North Pacific | Sea | 30° N to 60° N | 160° E to 130° W | |
| Eastern tropical Pacific | Sea | 10° S to 10° N | 140° W to 80° W | |
| Western tropical Pacific | Sea | 10° S to 10° N | 120° E to 170° E | |
| Tropical Atlantic | Sea | 10° S to 10° N | 40° W to 10° E | |
| Tropical Indian Ocean | Sea | 10° S to 10° N | 50° E to 100° E | |
| Arctic Ocean | Sea | 70° N to 90° N | All | |
| Southern Ocean | Sea | 90° S to 50° S | All | |

The checks of the latitude of a feature use zonal means in bands of 2°, or of the width of a cell, 90°/N, on a coarser grid. The peak of the tropical precipitation is the largest band from 30° S to 30° N, and a parabola through that band and its two neighbors places the peak inside the band. The subtropical high of each hemisphere is the largest band of the yearly sea-level pressure from 15° to 45°, placed in the same way. The edge of the trade winds in each hemisphere is the first latitude, from 15° toward 50°, where the yearly zonal-mean east-west wind changes from easterly to westerly. With no change, it is the band nearest to zero.

The pattern correlation of the precipitation is the centered Pearson correlation, weighted by area. The pattern correlation of a vector field is `Σ w (u u' + v v') / √(Σ w |V|² Σ w |V'|²)`. A cell falls in a half of the year if more than 70 % of its yearly precipitation falls from April to September or from October to March.

The check of each western boundary current divides the mean speed of the yearly current in its box by the mean speed in the interior of its basin, for the model and for the drifters. The value is the larger of `r` and `1/r`, with `r` the ratio of the model over the ratio of the drifters.

| Basin | Current | Box of the current | Interior |
| --- | --- | --- | --- |
| North Atlantic | Gulf Stream | 25° N to 40° N, 82° W to 65° W | 20° N to 40° N, 60° W to 30° W |
| North Pacific | Kuroshio | 25° N to 40° N, 125° E to 150° E | 15° N to 40° N, 170° E to 140° W |
| South Atlantic | Brazil Current | 40° S to 20° S, 55° W to 35° W | 35° S to 15° S, 30° W to 0° |
| Indian Ocean | Agulhas Current | 40° S to 25° S, 25° E to 40° E | 35° S to 15° S, 60° E to 100° E |
| South Pacific | East Australian Current | 38° S to 25° S, 150° E to 160° E | 35° S to 15° S, 180° to 120° W |

The Köppen score classifies the monthly temperature and precipitation of the run on each cell that is land in the model and in the observations, without the cells south of 60° S. It compares the classes with the reference classes and with the map of Beck et al., by area.

`scripts/isotherm-data/points.py` writes the yearly mean temperature of each land point of the 1° climatology of Beck et al., without Antarctica, to the file `earth-points.txt` of `isotherm-sim`. The height of a point is the mean of ETOPO 2022 over the land texels of the point. The check of the land points compares each point with the fine temperature of the model at that height, and it weights each point by its area.

North, Cahalan, and Coakley fit the yearly mean as `T(x) = T_0 + T_2 P_2(x)`, with `x` the sine of the latitude, `T_0 = 14.9 °C`, and `T_2 = −28.0 °C`. The equator is then `1.5 |T_2| = 42 °C` warmer than the pole. A test fits the same curve to the model after 12 years on a grid of 32 cells on each face, and it requires a difference within 5 °C of 42 °C.

Over land, the checks of temperature and precipitation use the climatology of Beck et al., not ERA5 or GPCP. The maps come from that climatology, so a model that passes those checks gets the inputs of the Köppen classes right. Beck et al. make the climatology from WorldClim V2, CHELSA V1.2, CHELSA V2.1, and CHPclim V1, moved to 1991 to 2020 with CRU TS V4.07 for temperature and GPCC V2022 for precipitation. They give it at 0.01°, 0.1°, 0.5°, and 1°. The coarse maps come from the 0.01° map by majority resampling, and the coarse climatologies come from the 0.01° climatology by averaging.

## References

Abramowitz, M., & Stegun, I. A. (1964). Handbook of Mathematical Functions with Formulas, Graphs, and Mathematical Tables. National Bureau of Standards.

Adler, R. F., Sapiano, M. R. P., Huffman, G. J., Wang, J.-J., Gu, G., Bolvin, D., Chiu, L., Schneider, U., Becker, A., Nelkin, E., Xie, P., Ferraro, R., & Shin, D.-B. (2018). The Global Precipitation Climatology Project (GPCP) monthly analysis (new version 2.3) and a review of 2017 global precipitation. Atmosphere, 9(4), 138. https://doi.org/10.3390/atmos9040138

Adler, R., Wang, J.-J., Sapiano, M., Huffman, G., Chiu, L., Xie, P.-P., Ferraro, R., Schneider, U., Becker, A., Bolvin, D., Nelkin, E., Gu, G., & NOAA CDR Program. (2017). Global Precipitation Climatology Project (GPCP) Climate Data Record (CDR), Version 2.3 (Monthly). NOAA National Centers for Environmental Information. https://doi.org/10.7289/V56971M6

Allen, R. G., Pereira, L. S., Raes, D., & Smith, M. (1998). Crop evapotranspiration: Guidelines for computing crop water requirements (FAO Irrigation and Drainage Paper 56). Food and Agriculture Organization of the United Nations. https://www.fao.org/3/X0490E/x0490e00.htm

Arakawa, A., & Lamb, V. R. (1977). Computational design of the basic dynamical processes of the UCLA general circulation model. Methods in Computational Physics, 17, 173–265. https://doi.org/10.1016/B978-0-12-460817-7.50009-4

Armour, K. C., Siler, N., Donohoe, A., & Roe, G. H. (2019). Meridional atmospheric heat transport constrained by energetics and mediated by large-scale diffusion. Journal of Climate, 32(12), 3655–3680. https://doi.org/10.1175/JCLI-D-18-0563.1. The model uses the revised manuscript of January 2019: https://eartharxiv.org/repository/object/1237/download/2843/

Barth, T. J., & Jespersen, D. C. (1989). The design and application of upwind schemes on unstructured meshes. AIAA Paper 89-0366. https://doi.org/10.2514/6.1989-366

Beck, H. E., McVicar, T. R., Vergopolan, N., Berg, A., Lutsko, N. J., Dufour, A., Zeng, Z., Jiang, X., van Dijk, A. I. J. M., & Miralles, D. G. (2023). High-resolution (1 km) Köppen-Geiger maps for 1901–2099 based on constrained CMIP6 projections. Scientific Data, 10, 724. https://doi.org/10.1038/s41597-023-02549-6

Beljaars, A. (2012). The stable boundary layer in the ECMWF model. ECMWF/GABLS Workshop on Diurnal Cycles and the Stable Boundary Layer, 7–10 November 2011, 1–10.

Beljaars, A. C. M., Brown, A. R., & Wood, N. (2004). A new parametrization of turbulent orographic form drag. Quarterly Journal of the Royal Meteorological Society, 130(599), 1327–1347. https://doi.org/10.1256/qj.03.73

Berger, A. L. (1978). Long-term variations of daily insolation and Quaternary climatic changes. Journal of the Atmospheric Sciences, 35(12), 2362–2367. https://doi.org/10.1175/1520-0469(1978)035<2362:ltvodi>2.0.co;2

Bolton, D. (1980). The computation of equivalent potential temperature. Monthly Weather Review, 108(7), 1046–1053. https://doi.org/10.1175/1520-0493(1980)108<1046:tcoept>2.0.co;2

Braithwaite, R. J. (1995). Positive degree-day factors for ablation on the Greenland ice sheet studied by energy-balance modelling. Journal of Glaciology, 41(137), 153–160. https://doi.org/10.3189/S0022143000017846

Briegleb, B. P., Bitz, C. M., Hunke, E. C., Lipscomb, W. H., Holland, M. M., Schramm, J. L., & Moritz, R. E. (2004). Scientific description of the sea ice component in the Community Climate System Model, Version 3 (NCAR Technical Note NCAR/TN-463+STR). National Center for Atmospheric Research. https://doi.org/10.5065/D6HH6H1P

Briggs, W. L., Henson, V. E., & McCormick, S. F. (2000). A Multigrid Tutorial (2nd ed.). SIAM. https://doi.org/10.1137/1.9780898719505

Brunette, C., Tremblay, L. B., & Newton, R. (2022). A new state-dependent parameterization for the free drift of sea ice. The Cryosphere, 16(2), 533–557. https://doi.org/10.5194/tc-16-533-2022

Budyko, M. I. (1969). The effect of solar radiation variations on the climate of the Earth. Tellus, 21(5), 611–619. https://doi.org/10.1111/j.2153-3490.1969.tb00466.x

Cahalan, R. F., Ridgway, W., Wiscombe, W. J., Bell, T. L., & Snider, J. B. (1994). The albedo of fractal stratocumulus clouds. Journal of the Atmospheric Sciences, 51(16), 2434–2455. https://doi.org/10.1175/1520-0469(1994)051<2434:TAOFSC>2.0.CO;2

Calov, R., & Greve, R. (2005). A semi-analytical solution for the positive degree-day model with stochastic temperature variations. Journal of Glaciology, 51(172), 173–175. https://doi.org/10.3189/172756505781829601

Chou, M.-D., Suarez, M. J., Liang, X.-Z., & Yan, M. M.-H. (2001). A thermal infrared radiation parameterization for atmospheric studies. NASA Technical Memorandum 2001-104606, Vol. 19. NASA Goddard Space Flight Center.

Copernicus Climate Change Service. (2019). ERA5 monthly averaged data on single levels from 1940 to present. Copernicus Climate Change Service (C3S) Climate Data Store (CDS). https://doi.org/10.24381/cds.f17050d7

Codron, F. (2012). Ekman heat transport for slab oceans. Climate Dynamics, 38(1–2), 379–389. https://doi.org/10.1007/s00382-011-1031-3

DeCosmo, J., Katsaros, K. B., Smith, S. D., Anderson, R. J., Oost, W. A., Bumke, K., & Chadwick, H. (1996). Air-sea exchange of water vapor and sensible heat: The Humidity Exchange Over the Sea (HEXOS) results. Journal of Geophysical Research: Oceans, 101(C5), 12001–12016. https://doi.org/10.1029/95JC03796

Dickinson, R. E., Henderson-Sellers, A., & Kennedy, P. J. (1993). Biosphere-Atmosphere Transfer Scheme (BATS) Version 1e as coupled to the NCAR Community Climate Model (NCAR Technical Note NCAR/TN-387+STR). https://doi.org/10.5065/D67W6959

Donohoe, A., & Battisti, D. S. (2011). Atmospheric and surface contributions to planetary albedo. Journal of Climate, 24(16), 4402–4418. https://doi.org/10.1175/2011JCLI3946.1. The model uses the revised manuscript of 12 November 2010: https://atmos.uw.edu/~david/Donohoe_Battisti_Albedo.pdf

Durran, D. R., & Blossey, P. N. (2012). Implicit–explicit multistep methods for fast-wave–slow-wave problems. Monthly Weather Review, 140(4), 1307–1325. https://doi.org/10.1175/MWR-D-11-00088.1

ECMWF (2003). IFS documentation CY25r1, Part IV: Physical processes. European Centre for Medium-Range Weather Forecasts.

ECMWF. (2021). IFS Documentation CY47R3 – Part IV: Physical processes. European Centre for Medium-Range Weather Forecasts. https://doi.org/10.21957/eyrpir4vj

Ekman, V. W. (1905). On the influence of the earth's rotation on ocean-currents. Arkiv för Matematik, Astronomi och Fysik, 2(11), 1–52.

Essery, R. (2006). Snow modelling. In ECMWF Seminar on Polar Meteorology, 4–8 September 2006 (pp. 129–142). European Centre for Medium-Range Weather Forecasts.

Elipot, S., Lumpkin, R., Perez, R. C., Lilly, J. M., Early, J. J., & Sykulski, A. M. (2016). A global surface drifter data set at hourly resolution. Journal of Geophysical Research: Oceans, 121(5), 2937–2966. https://doi.org/10.1002/2016JC011716

Elipot, S., Sykulski, A., Lumpkin, R., Centurioni, L., & Pazos, M. (2022). Hourly location, current velocity, and temperature collected from Global Drifter Program drifters world-wide, version 2.01. NOAA National Centers for Environmental Information. https://doi.org/10.25921/x46c-3620

European Centre for Medium-Range Weather Forecasts. (2019). ERA5 Reanalysis (Monthly Mean 0.25 Degree Latitude-Longitude Grid). NSF National Center for Atmospheric Research. https://doi.org/10.5065/P8GT-0R61

Ferziger, J. H., & Perić, M. (2002). Computational Methods for Fluid Dynamics (3rd ed.). Springer.

Flato, G. M., & Hibler, W. D. (1992). Modeling pack ice as a cavitating fluid. Journal of Physical Oceanography, 22(6), 626–651. https://doi.org/10.1175/1520-0485(1992)022<0626:MPIAAC>2.0.CO;2

Forgan, D. (2014). Assessing circumbinary habitable zones using latitudinal energy balance modelling. Monthly Notices of the Royal Astronomical Society, 437(2), 1352–1361. https://doi.org/10.1093/mnras/stt1964

Byrne, M. P., & O'Gorman, P. A. (2013). Land-ocean warming contrast over a wide range of climates: Convective quasi-equilibrium theory and idealized simulations. Journal of Climate, 26(12), 4000–4016. https://doi.org/10.1175/jcli-d-12-00262.1

Frierson, D. M. W. (2007). The dynamics of idealized convection schemes and their effect on the zonally averaged tropical circulation. Journal of the Atmospheric Sciences, 64(6), 1959–1976. https://doi.org/10.1175/JAS3935.1

Frierson, D. M. W., Held, I. M., & Zurita-Gotor, P. (2006). A gray-radiation aquaplanet moist GCM. Part I: Static stability and eddy scale. Journal of the Atmospheric Sciences, 63(10), 2548–2566. https://doi.org/10.1175/jas3753.1

Frierson, D. M. W., Held, I. M., & Zurita-Gotor, P. (2007). A gray-radiation aquaplanet moist GCM. Part II: Energy transports in altered climates. Journal of the Atmospheric Sciences, 64(5), 1680–1693. https://doi.org/10.1175/jas3913.1

Frierson, D. M. W., Lu, J., & Chen, G. (2007). Width of the Hadley cell in simple and comprehensive general circulation models. Geophysical Research Letters, 34(18), L18804. https://doi.org/10.1029/2007gl031115

Geleyn, J.-F., & Hollingsworth, A. (1979). An economical analytical method for the computation of the interaction between scattering and line absorption of radiation. Contributions to Atmospheric Physics, 52, 1–16.

Gent, P. R., & McWilliams, J. C. (1990). Isopycnal mixing in ocean circulation models. Journal of Physical Oceanography, 20(1), 150–155. https://doi.org/10.1175/1520-0485(1990)020<0150:IMIOCM>2.0.CO;2

Gill, A. E. (1968). A linear model of the Antarctic Circumpolar Current. Journal of Fluid Mechanics, 32(3), 465–488. https://doi.org/10.1017/S0022112068000868

Godfrey, J. S. (1989). A Sverdrup model of the depth-integrated flow for the world ocean allowing for island circulations. Geophysical and Astrophysical Fluid Dynamics, 45(1–2), 89–112. https://doi.org/10.1080/03091928908208894

Green, J. S. A. (1970). Transfer properties of the large-scale eddies and the general circulation of the atmosphere. Quarterly Journal of the Royal Meteorological Society, 96(408), 157–185. https://doi.org/10.1002/qj.49709640802

Hartmann, D. L. (2016). Global Physical Climatology (2nd ed.). Elsevier.

Held, I. M. (1975). Momentum transport by quasi-geostrophic eddies. Journal of the Atmospheric Sciences, 32(7), 1494–1497. https://doi.org/10.1175/1520-0469(1975)032<1494:MTBQGE>2.0.CO;2

Held, I. M. (2000). The general circulation of the atmosphere. In Proceedings of the 2000 Program in Geophysical Fluid Dynamics. Woods Hole Oceanographic Institution.

Held, I. M., & Hou, A. Y. (1980). Nonlinear axially symmetric circulations in a nearly inviscid atmosphere. Journal of the Atmospheric Sciences, 37(3), 515–533. https://doi.org/10.1175/1520-0469(1980)037<0515:nascia>2.0.co;2

Held, I. M., & Larichev, V. D. (1996). A scaling theory for horizontally homogeneous, baroclinically unstable flow on a beta plane. Journal of the Atmospheric Sciences, 53(7), 946–952. https://doi.org/10.1175/1520-0469(1996)053<0946:ASTFHH>2.0.CO;2

Held, I. M., & Suarez, M. J. (1994). A proposal for the intercomparison of the dynamical cores of atmospheric general circulation models. Bulletin of the American Meteorological Society, 75(10), 1825–1830. https://doi.org/10.1175/1520-0477(1994)075<1825:APFTIO>2.0.CO;2

Hersbach, H., Bell, B., Berrisford, P., Hirahara, S., Horányi, A., Muñoz-Sabater, J., Nicolas, J., Peubey, C., Radu, R., Schepers, D., Simmons, A., Soci, C., Abdalla, S., Abellan, X., Balsamo, G., Bechtold, P., Biavati, G., Bidlot, J., Bonavita, M., … Thépaut, J.-N. (2020). The ERA5 global reanalysis. Quarterly Journal of the Royal Meteorological Society, 146(730), 1999–2049. https://doi.org/10.1002/qj.3803

Hibler, W. D., & Ackley, S. F. (1982). On modeling the Weddell Sea pack ice. Annals of Glaciology, 3, 125–130. https://doi.org/10.3189/S0260305500002640

Hock, R. (2003). Temperature index melt modelling in mountain areas. Journal of Hydrology, 282(1–4), 104–115. https://doi.org/10.1016/S0022-1694(03)00257-9

Holtslag, A. A. M., & Boville, B. A. (1993). Local versus nonlocal boundary-layer diffusion in a global climate model. Journal of Climate, 6(10), 1825–1842. https://doi.org/10.1175/1520-0442(1993)006<1825:LVNBLD>2.0.CO;2

Holton, J. R., & Hakim, G. J. (2013). An Introduction to Dynamic Meteorology (5th ed.). Academic Press.

Hunke, E. C., & Lipscomb, W. H. (2010). CICE: the Los Alamos sea ice model documentation and software user's manual, version 4.1 (LA-CC-06-012). Los Alamos National Laboratory.

Hwang, Y.-T., & Frierson, D. M. W. (2010). Increasing atmospheric poleward energy transport with global warming. Geophysical Research Letters, 37(24), L24807. https://doi.org/10.1029/2010gl045440

Jablonowski, C., & Williamson, D. L. (2006). A baroclinic instability test case for atmospheric model dynamical cores. Quarterly Journal of the Royal Meteorological Society, 132(621C), 2943–2975. https://doi.org/10.1256/qj.06.12

Jasak, H. (1996). Error analysis and estimation for the finite volume method with applications to fluid flows (PhD thesis). Imperial College London.

Jennings, K. S., Winchell, T. S., Livneh, B., & Molotch, N. P. (2018). Spatial variation of the rain–snow temperature threshold across the Northern Hemisphere. Nature Communications, 9, 1148. https://doi.org/10.1038/s41467-018-03629-7

Jolly, W. M., Nemani, R., & Running, S. W. (2005). A generalized, bioclimatic index to predict foliar phenology in response to climate. Global Change Biology, 11(4), 619–632. https://doi.org/10.1111/j.1365-2486.2005.00930.x

Joshi, M. M., & Haberle, R. M. (2012). Suppression of the water ice and snow albedo feedback on planets orbiting red dwarf stars and the subsequent widening of the habitable zone. Astrobiology, 12(1), 3–8. https://doi.org/10.1089/ast.2011.0668

Karger, D. N., Conrad, O., Böhner, J., Kawohl, T., Kreft, H., Soria-Auza, R. W., Zimmermann, N. E., Linder, H. P., & Kessler, M. (2017). Climatologies at high resolution for the earth's land surface areas. Scientific Data, 4, 170122. https://doi.org/10.1038/sdata.2017.122

Kiehl, J. T., & Trenberth, K. E. (1997). Earth's annual global mean energy budget. Bulletin of the American Meteorological Society, 78(2), 197–208. https://doi.org/10.1175/1520-0477(1997)078<0197:EAGMEB>2.0.CO;2

Kiehl, J. T., Hack, J. J., Bonan, G. B., Boville, B. A., Briegleb, B. P., Williamson, D. L., & Rasch, P. J. (1998). The National Center for Atmospheric Research Community Climate Model: CCM3. Journal of Climate, 11(6), 1131–1149. https://doi.org/10.1175/1520-0442(1998)011<1131:TNCFAR>2.0.CO;2

Kimura, N. (2004). Sea ice motion in response to surface wind and ocean current in the Southern Ocean. Journal of the Meteorological Society of Japan, 82(4), 1223–1231. https://doi.org/10.2151/jmsj.2004.1223

King, M. D., Platnick, S., Menzel, W. P., Ackerman, S. A., & Hubanks, P. A. (2013). Spatial and temporal distribution of clouds observed by MODIS onboard the Terra and Aqua satellites. IEEE Transactions on Geoscience and Remote Sensing, 51(7), 3826–3852. https://doi.org/10.1109/TGRS.2012.2227333

Klein, S. A., & Hartmann, D. L. (1993). The seasonal cycle of low stratiform clouds. Journal of Climate, 6(8), 1587–1606. https://doi.org/10.1175/1520-0442(1993)006<1587:TSCOLS>2.0.CO;2

Kopparapu, R. K., Ramirez, R., Kasting, J. F., Eymet, V., Robinson, T. D., Mahadevan, S., Terrien, R. C., Domagal-Goldman, S., Meadows, V., & Deshpande, R. (2013). Habitable zones around main-sequence stars: New estimates. The Astrophysical Journal, 765(2), 131. https://doi.org/10.1088/0004-637x/765/2/131

Kopparapu, R. K., Ramirez, R. M., SchottelKotte, J., Kasting, J. F., Domagal-Goldman, S., & Eymet, V. (2014). Habitable zones around main-sequence stars: Dependence on planetary mass. The Astrophysical Journal Letters, 787(2), L29. https://doi.org/10.1088/2041-8205/787/2/l29

Large, W. G., & Pond, S. (1981). Open ocean momentum flux measurements in moderate to strong winds. Journal of Physical Oceanography, 11(3), 324–336. https://doi.org/10.1175/1520-0485(1981)011<0324:OOMFMI>2.0.CO;2

Lindzen, R. S., & Hou, A. Y. (1988). Hadley circulations for zonally averaged heating centered off the equator. Journal of the Atmospheric Sciences, 45(17), 2416–2427. https://doi.org/10.1175/1520-0469(1988)045<2416:hcfzah>2.0.co;2

Lindzen, R. S., & Nigam, S. (1987). On the role of sea surface temperature gradients in forcing low-level winds and convergence in the tropics. Journal of the Atmospheric Sciences, 44(17), 2418–2436. https://doi.org/10.1175/1520-0469(1987)044<2418:otross>2.0.co;2

Lacis, A. A., & Hansen, J. (1974). A parameterization for the absorption of solar radiation in the Earth's atmosphere. Journal of the Atmospheric Sciences, 31(1), 118–133. https://doi.org/10.1175/1520-0469(1974)031<0118:apftao>2.0.co;2

Loeb, N. G., Doelling, D. R., Wang, H., Su, W., Nguyen, C., Corbett, J. G., Liang, L., Mitrescu, C., Rose, F. G., & Kato, S. (2018). Clouds and the Earth's Radiant Energy System (CERES) Energy Balanced and Filled (EBAF) Top-of-Atmosphere (TOA) Edition-4.0 data product. Journal of Climate, 31(2), 895–918. https://doi.org/10.1175/JCLI-D-17-0208.1

Lu, J., Zhou, W., Kong, H., Leung, L. R., Harrop, B., & Song, F. (2022). On the diffusivity of moist static energy and implications for the polar amplification response to climate warming. Journal of Climate, 35(21), 3527–3546. https://doi.org/10.1175/JCLI-D-21-0721.1

Manabe, S. (1969). Climate and the ocean circulation: I. The atmospheric circulation and the hydrology of the earth's surface. Monthly Weather Review, 97(11), 739–774. https://doi.org/10.1175/1520-0493(1969)097<0739:catoc>2.3.co;2

Manabe, S., Smagorinsky, J., & Strickler, R. F. (1965). Simulated climatology of a general circulation model with a hydrologic cycle. Monthly Weather Review, 93(12), 769–798. https://doi.org/10.1175/1520-0493(1965)093<0769:SCOAGC>2.3.CO;2

Merlis, T. M., & Schneider, T. (2010). Atmospheric dynamics of Earth-like tidally locked aquaplanets. Journal of Advances in Modeling Earth Systems, 2(4), 13. https://doi.org/10.3894/james.2010.2.13

Monsi, M., & Saeki, T. (1953). Über den Lichtfaktor in den Pflanzengesellschaften und seine Bedeutung für die Stoffproduktion. Japanese Journal of Botany, 14, 22–52.

Murray, C. D., & Dermott, S. F. (1999). Solar System Dynamics. Cambridge University Press. https://doi.org/10.1017/cbo9781139174817

Mlawer, E. J., Taubman, S. J., Brown, P. D., Iacono, M. J., & Clough, S. A. (1997). Radiative transfer for inhomogeneous atmospheres: RRTM, a validated correlated-k model for the longwave. Journal of Geophysical Research, 102(D14), 16663–16682. https://doi.org/10.1029/97jd00237

Myhre, G., Highwood, E. J., Shine, K. P., & Stordal, F. (1998). New estimates of radiative forcing due to well mixed greenhouse gases. Geophysical Research Letters, 25(14), 2715–2718. https://doi.org/10.1029/98gl01908

NOAA National Centers for Environmental Information. (2022). ETOPO 2022 15 Arc-Second Global Relief Model. NOAA National Centers for Environmental Information. https://doi.org/10.25921/fd45-gt74

North, G. R. (1975). Theory of energy-balance climate models. Journal of the Atmospheric Sciences, 32(11), 2033–2043. https://doi.org/10.1175/1520-0469(1975)032<2033:toebcm>2.0.co;2

North, G. R., Cahalan, R. F., & Coakley, J. A. (1981). Energy balance climate models. Reviews of Geophysics and Space Physics, 19(1), 91–121. https://doi.org/10.1029/rg019i001p00091

Patankar, S. V. (1980). Numerical Heat Transfer and Fluid Flow. Hemisphere Publishing.

Pedlosky, J., Pratt, L. J., Spall, M. A., & Helfrich, K. R. (1997). Circulation around islands and ridges. Journal of Marine Research, 55(6), 1199–1251.

Peel, M. C., Finlayson, B. L., & McMahon, T. A. (2007). Updated world map of the Köppen-Geiger climate classification. Hydrology and Earth System Sciences, 11(5), 1633–1644. https://doi.org/10.5194/hess-11-1633-2007

Pierrehumbert, R. T. (2010). Principles of Planetary Climate. Cambridge University Press. https://doi.org/10.1017/cbo9780511780783

Pierrehumbert, R. T. (2011). A palette of climates for Gliese 581g. The Astrophysical Journal Letters, 726(1), L8. https://doi.org/10.1088/2041-8205/726/1/l8

Popp, M., & Eggl, S. (2017). Climate variations on Earth-like circumbinary planets. Nature Communications, 8, 14957. https://doi.org/10.1038/ncomms14957

Rabatel, A., et al. (2013). Current state of glaciers in the tropical Andes: a multi-century perspective on glacier evolution and climate change. The Cryosphere, 7, 81–102. https://doi.org/10.5194/tc-7-81-2013

Ralph, E. A., & Niiler, P. P. (1999). Wind-driven currents in the tropical Pacific. Journal of Physical Oceanography, 29(9), 2121–2129.

Roach, C. J., Balwada, D., & Speer, K. (2018). Global observations of horizontal mixing from Argo float and surface drifter trajectories. Journal of Geophysical Research: Oceans, 123(7), 4560–4575. https://doi.org/10.1029/2018JC013750

Rossow, W. B., & Schiffer, R. A. (1999). Advances in understanding clouds from ISCCP. Bulletin of the American Meteorological Society, 80(11), 2261–2287. https://doi.org/10.1175/1520-0477(1999)080<2261:AIUCFI>2.0.CO;2

Räisänen, P., et al. (2014). Evaluation of North Eurasian snow-off dates in the ECHAM5.4 atmospheric general circulation model. Geoscientific Model Development, 7, 3037–3057. https://doi.org/10.5194/gmd-7-3037-2014

Rančić, M., Purser, R. J., & Mesinger, F. (1996). A global shallow-water model using an expanded spherical cube: Gnomonic versus conformal coordinates. Quarterly Journal of the Royal Meteorological Society, 122(532), 959–982. https://doi.org/10.1002/qj.49712253209

Reeh, N. (1991). Parameterization of melt rate and surface temperature on the Greenland ice sheet. Polarforschung, 59(3), 113–128. https://doi.org/10.2312/polarforschung.59.3.113

Ringler, T. D., Thuburn, J., Klemp, J. B., & Skamarock, W. C. (2010). A unified approach to energy conservation and potential vorticity dynamics for arbitrarily-structured C-grids. Journal of Computational Physics, 229(9), 3065–3090. https://doi.org/10.1016/j.jcp.2009.12.007

Robinson, T. D., & Catling, D. C. (2012). An analytic radiative-convective model for planetary atmospheres. The Astrophysical Journal, 757(1), 104. https://doi.org/10.1088/0004-637X/757/1/104

Roe, G. H. (2005). Orographic precipitation. Annual Review of Earth and Planetary Sciences, 33, 645–671. https://doi.org/10.1146/annurev.earth.33.092203.122541

Roesch, A., Wild, M., Gilgen, H., & Ohmura, A. (2001). A new snow cover fraction parametrization for the ECHAM4 GCM. Climate Dynamics, 17(12), 933–946. https://doi.org/10.1007/s003820100153

Ronchi, C., Iacono, R., & Paolucci, P. S. (1996). The "cubed sphere": A new method for the solution of partial differential equations in spherical geometry. Journal of Computational Physics, 124(1), 93–114. https://doi.org/10.1006/jcph.1996.0047

Saad, Y. (2003). Iterative Methods for Sparse Linear Systems (2nd ed.). SIAM. https://doi.org/10.1137/1.9780898718003

Saad, Y., & Schultz, M. H. (1986). GMRES: A generalized minimal residual algorithm for solving nonsymmetric linear systems. SIAM Journal on Scientific and Statistical Computing, 7(3), 856–869. https://doi.org/10.1137/0907058

Sagan, C., & Pollack, J. B. (1967). Anisotropic nonconservative scattering and the clouds of Venus. Journal of Geophysical Research, 72(2), 469–477. https://doi.org/10.1029/JZ072i002p00469

Shu, C.-W., & Osher, S. (1988). Efficient implementation of essentially non-oscillatory shock-capturing schemes. Journal of Computational Physics, 77(2), 439–471. https://doi.org/10.1016/0021-9991(88)90177-5

Simmons, A. J., & Burridge, D. M. (1981). An energy and angular momentum conserving vertical finite-difference scheme and hybrid vertical coordinates. Monthly Weather Review, 109(4), 758–766. https://doi.org/10.1175/1520-0493(1981)109<0758:AEAAMC>2.0.CO;2

Simmons, A. J., & Chen, J. (1991). The calculation of geopotential and the pressure gradient in the ECMWF atmospheric model: Influence on the simulation of the polar atmosphere and on temperature analyses. Quarterly Journal of the Royal Meteorological Society, 117(497), 29–58. https://doi.org/10.1002/qj.49711749703

Skamarock, W. C. (2006). Positive-definite and monotonic limiters for unrestricted-time-step transport schemes. Monthly Weather Review, 134(8), 2241–2250. https://doi.org/10.1175/MWR3170.1

Slingo, J. M. (1987). The development and verification of a cloud prediction scheme for the ECMWF model. Quarterly Journal of the Royal Meteorological Society, 113(477), 899–927. https://doi.org/10.1002/qj.49711347710

Stephens, G. L. (1978). Radiation profiles in extended water clouds. II: Parameterization schemes. Journal of the Atmospheric Sciences, 35(11), 2123–2132. https://doi.org/10.1175/1520-0469(1978)035<2123:RPIEWC>2.0.CO;2

Stone, P. H. (1972). A simplified radiative-dynamical model for the static stability of rotating atmospheres. Journal of the Atmospheric Sciences, 29(3), 405–418. https://doi.org/10.1175/1520-0469(1972)029<0405:ASRDMF>2.0.CO;2

Stull, R. B. (1988). An Introduction to Boundary Layer Meteorology. Kluwer Academic Publishers. https://doi.org/10.1007/978-94-009-3027-8

Stull, R. (2011). Wet-bulb temperature from relative humidity and air temperature. Journal of Applied Meteorology and Climatology, 50(11), 2267–2269. https://doi.org/10.1175/JAMC-D-11-0143.1

Séférian, R., Baek, S., Boucher, O., Dufresne, J.-L., Decharme, B., Saint-Martin, D., & Roehrig, R. (2018). An interactive ocean surface albedo scheme (OSAv1.0): formulation and evaluation in ARPEGE-Climat (V6.1) and LMDZ (V5A). Geoscientific Model Development, 11(1), 321–338. https://doi.org/10.5194/gmd-11-321-2018

Sellers, W. D. (1969). A global climatic model based on the energy balance of the earth-atmosphere system. Journal of Applied Meteorology, 8(3), 392–400. https://doi.org/10.1175/1520-0450(1969)008<0392:agcmbo>2.0.co;2

Serreze, M. C., Barrett, A. P., Slater, A. G., Steele, M., Zhang, J., & Trenberth, K. E. (2007). The large-scale energy budget of the Arctic. Journal of Geophysical Research: Atmospheres, 112, D11122. https://doi.org/10.1029/2006JD008230

Shields, A. L., Meadows, V. S., Bitz, C. M., Pierrehumbert, R. T., Joshi, M. M., & Robinson, T. D. (2013). The effect of host star spectral energy distribution and ice-albedo feedback on the climate of extrasolar planets. Astrobiology, 13(8), 715–739. https://doi.org/10.1089/ast.2012.0961

Showman, A. P., Wordsworth, R. D., Merlis, T. M., & Kaspi, Y. (2013). Atmospheric circulation of terrestrial exoplanets. In S. J. Mackwell, A. A. Simon-Miller, J. W. Harder, & M. A. Bullock (Eds.), Comparative Climatology of Terrestrial Planets (pp. 277–326). University of Arizona Press. https://doi.org/10.2458/azu_uapress_9780816530595-ch12

Slingo, J. M. (1987). The development and verification of a cloud prediction scheme for the ECMWF model. Quarterly Journal of the Royal Meteorological Society, 113(477), 899–927. https://doi.org/10.1002/qj.49711347710

Smith, R. B., & Barstad, I. (2004). A linear theory of orographic precipitation. Journal of the Atmospheric Sciences, 61(12), 1377–1391. https://doi.org/10.1175/1520-0469(2004)061<1377:altoop>2.0.co;2

Spiegel, D. S., Menou, K., & Scharf, C. A. (2008). Habitable climates. The Astrophysical Journal, 681(2), 1609–1623. https://doi.org/10.1086/588089

Stommel, H. (1948). The westward intensification of wind-driven ocean currents. Transactions, American Geophysical Union, 29(2), 202–206. https://doi.org/10.1029/tr029i002p00202

Stull, R. (2017). Practical Meteorology: An Algebra-based Survey of Atmospheric Science (v1.02). University of British Columbia. https://www.eoas.ubc.ca/books/Practical_Meteorology/

Sverdrup, H. U. (1947). Wind-driven currents in a baroclinic ocean; with application to the equatorial currents of the eastern Pacific. Proceedings of the National Academy of Sciences, 33(11), 318–326. https://doi.org/10.1073/pnas.33.11.318

Thorndike, A. S., & Colony, R. (1982). Sea ice motion in response to geostrophic winds. Journal of Geophysical Research, 87(C8), 5845–5852. https://doi.org/10.1029/JC087iC08p05845

Thornthwaite, C. W. (1948). An approach toward a rational classification of climate. Geographical Review, 38(1), 55–94. https://doi.org/10.2307/210739

Thuburn, J., Ringler, T. D., Skamarock, W. C., & Klemp, J. B. (2009). Numerical representation of geostrophic modes on arbitrarily structured C-grids. Journal of Computational Physics, 228(22), 8321–8335. https://doi.org/10.1016/j.jcp.2009.08.006

Tiedtke, M. (1996). An extension of cloud-radiation parameterization in the ECMWF model: The representation of subgrid-scale variations of optical depth. Monthly Weather Review, 124(4), 745–750. https://doi.org/10.1175/1520-0493(1996)124<0745:AEOCRP>2.0.CO;2

Trottenberg, U., Oosterlee, C. W., & Schüller, A. (2001). Multigrid. Academic Press.

UNEP. (1992). World Atlas of Desertification (N. Middleton & D. S. G. Thomas, Eds.). Edward Arnold.

Vallis, G. K. (2017). Atmospheric and Oceanic Fluid Dynamics (2nd ed.). Cambridge University Press. https://doi.org/10.1017/9781107588417

Viterbo, P., Beljaars, A., Mahfouf, J.-F., & Teixeira, J. (1999). The representation of soil moisture freezing and its impact on the stable boundary layer. Quarterly Journal of the Royal Meteorological Society, 125(559), 2401–2426. https://doi.org/10.1002/qj.49712555904

Yu, H., Kaufman, Y. J., Chin, M., Feingold, G., Remer, L. A., Anderson, T. L., Balkanski, Y., Bellouin, N., Boucher, O., Christopher, S., DeCola, P., Kahn, R., Koch, D., Loeb, N., Reddy, M. S., Schulz, M., Takemura, T., & Zhou, M. (2006). A review of measurement-based assessments of the aerosol direct radiative effect and forcing. Atmospheric Chemistry and Physics, 6(3), 613–666. https://doi.org/10.5194/acp-6-613-2006

van der Vorst, H. A. (1992). Bi-CGSTAB: A fast and smoothly converging variant of Bi-CG for the solution of nonsymmetric linear systems. SIAM Journal on Scientific and Statistical Computing, 13(2), 631–644. https://doi.org/10.1137/0913035

Widger, W. K., & Woodall, M. P. (1976). Integration of the Planck blackbody radiation function. Bulletin of the American Meteorological Society, 57(10), 1217–1219. https://doi.org/10.1175/1520-0477(1976)057<1217:iotpbr>2.0.co;2

Wild, M., Hakuba, M. Z., Folini, D., Dütsch, M., Schär, C., & Ohmura, A. (2019). The cloud-free global energy balance and inferred cloud radiative effects: An assessment based on direct observations and climate models. Climate Dynamics, 52, 4787–4812. https://doi.org/10.1007/s00382-018-4413-y

Williams, D. M. (2025). arXiv:2508.09353.

Williams, D. M., & Kasting, J. F. (1997). Habitable planets with high obliquities. Icarus, 129(1), 254–267. https://doi.org/10.1006/icar.1997.5759

Willmott, C. J., Rowe, C. M., & Mintz, Y. (1985). Climatology of the terrestrial seasonal water cycle. Journal of Climatology, 5(6), 589–606. https://doi.org/10.1002/joc.3370050602

Yang, J., Cowan, N. B., & Abbot, D. S. (2013). Stabilizing cloud feedback dramatically expands the habitable zone of tidally locked planets. The Astrophysical Journal Letters, 771(2), L45. https://doi.org/10.1088/2041-8205/771/2/l45

Zalesak, S. T. (1979). Fully multidimensional flux-corrected transport algorithms for fluids. Journal of Computational Physics, 31(3), 335–362. https://doi.org/10.1016/0021-9991(79)90051-2
