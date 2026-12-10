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

The infrared has two bands. The window band is the emission between 8 and 12 µm. Its share `f_w(T)` of the emission `σ T⁴` is the difference of the Planck integrals of the section "Star spectrum and two bands" at the two edges. `f_w` is 0.253 at 288 K. Outside the window band, the air is gray. In the window band, ozone and the continuum of water vapor absorb. Each band follows the Eddington approximation of a gray atmosphere:

```
OLR = (1 − f_w(T)) σ T⁴ / (1 + 3τ/4) + f_w(T) σ T⁴ / (1 + 3τ_w/4)
τ = (p_s / p_0)^n (τ_0 + k_CO2 ln(c_CO2 / c_CO2,0) + k_CH4 (sqrt(c_CH4) − sqrt(c_CH4,0)) + k_H2O ln(1 + q / q_ref))
τ_w = (p_s / p_0)^n τ_O3 + C_s(T) e N_w / 2
C_s(T) = C_s0 (296 K / T)^m
```

`p_s` is the surface pressure. Pressure broadening makes the lines wider, so the optical depth grows faster than the mass of the air. Robinson and Catling (2012), Eq. 6, p. 3, give `n = 2` for a well-mixed gas with pressure-broadened lines, and `n = 1` only where the opacity does not depend on the pressure. The model uses `n = 2`. The terms in CO2 and CH4 follow the forms of the radiative forcing of Myhre et al. (1998). The term in water vapor uses the specific humidity `q` at the surface temperature of the cell, so the water vapor feedback follows. The forcing of water vapor grows with the logarithm of `q`, as the forcing of CO2 does.

A change of `τ` of 1 changes the OLR of the Earth by about 110 W/m², so `k_CO2 = 5.35 / 110` and `k_CH4 = 1.14 / 110`, from the coefficients of Myhre et al. `k_H2O = 0.25` and `q_ref = 0.001`. `τ_0 = 0.23` is tuned to the clear-sky OLR of CERES, 265.9 W/m² (NASA 2021, Table 2-1). At 288 K, the clear sky has `τ = 0.79`, `τ_w = 0.28`, and an OLR of 265 W/m².

The continuum of the window band is the self-continuum of water vapor. It grows with the vapor pressure `e` and with the number of molecules of vapor above the ground, so it grows with `e²`. `e = RH e_s(T)`, and `N_w = e H_q / (k_B T)` is the column of molecules of vapor, with the scale height `H_q` of the section "Humidity and evaporation". The product of `e` and the number density falls with the scale height `H_q / 2`. Röske et al. (2025) measure the self-continuum in the window band: 9.2 × 10⁻²³ cm² molecule⁻¹ atm⁻¹ at its smallest, near 1166 cm⁻¹, at 294.2 K, with larger values below 900 cm⁻¹. The value of about 1.5 × 10⁻²² at 944 cm⁻¹ is not a measured value. It follows from their result of 13 % below the value of Cormier et al. (2005) at that wavenumber. The model takes `C_s0 = 1.5 × 10⁻²²` cm² molecule⁻¹ atm⁻¹. The temperature exponent `m` of the continuum of MT_CKD 4.2 is 5 to 7 in the window band (Röske et al. 2025), and the model takes `m = 6`. At 300 K, the continuum takes 20 W/m² from the OLR. Röske et al. give 12.8 W/m² for the whole continuum of a tropical atmosphere. The single layer of the model has no fall of the temperature with height, so its continuum takes more.

In tier 1, `q = RH q_s(T)` with the fixed `RH` of the section "Transport of moist static energy". In tier 2, the gray band and the continuum of the window band take the relative humidity of the model, `RH = clamp(q / q_s(T_a), 0.05, 1)`. `q` is the humidity of the cell from the section "Humidity and evaporation", and `T_a` is the free air at the height of the cell. `q_s` is the saturation of the gray band. The bound 0.05 is a numerical limit. The step of the temperature keeps `q` of the cell, so the derivatives of the optical depths by the temperature keep `q`, not `RH`. The moist static energy keeps the fixed `RH`, and so do the spin-up and the cards. The latent heat of the ground takes `q` of the cell, from the section "Humidity and evaporation".

Kiehl and Trenberth (1997) give a clear-sky greenhouse effect of 125 W/m², of which water vapor gives 75 W/m² and CO2 gives 32 W/m². The other gases thus give 18 W/m². CH4 is in the gray band, so ozone and N2O have less than 18 W/m². `τ_O3 = 0.2` is tuned. It makes the ozone take 11.5 W/m² from the OLR at 288 K.

A surface that is warmer or colder than its air sends more or less infrared to space. The share of the infrared of the surface that goes through the air is the share through each band, with 1.66 the diffusivity factor for a flux. The clouds are black in the window band, so they close it. The infrared that the air absorbs goes into `F`.

```
t = (1 − f_w) exp(−1.66 (τ + Δτ_c c)) + (1 − c) f_w exp(−1.66 τ_w)
W = t σ (T_g⁴ − T_a⁴)
F_lw = (1 − t) σ (T_g⁴ − T_a⁴)
```

`T_a` is the air at the height of the cell, and `c` is the cloud cover of the section "Clouds". A surface at the temperature of its air adds nothing.

Sources: Pierrehumbert (2010), Frierson, Held, and Zurita-Gotor (2006), Myhre et al. (1998), Kiehl and Trenberth (1997), Röske et al. (2025), Cormier et al. (2005), NASA (2021).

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

### Drift of the sea ice

The sea ice moves with the wind in free drift. The drift velocity is a share of the wind at 10 m, turned to the right in the north and to the left in the south.

```
u_ice = a R(∓θ) u_10
```

Nansen (1902) gives a drift of about 2 % of the near-surface wind, 20° to 40° to the right of it, as Brunette et al. (2022, Sect. 1) cite him. Brunette et al. fit the free drift of the Arctic ice to the 10 m wind of ERA5. With a constant factor, they give 1 % to 2.5 % (Sect. 3.3), and their local fits are from 0 to 2.5 % (Sect. 4.2). Their best fit depends on the thickness `h_i` of the ice, Eq. 8: `a(h_i) = a_h (1 − β_h h_i)` with `a_h = 2.0 %`, `β_h = 0.17 m⁻¹`, and `θ_h = 25°` (Sect. 4.3 and abstract), so the drift falls to 0 at 5.9 m. The model uses the constant form with `a = a_h = 0.02` and `θ = θ_h = 25°`, without the term of the thickness. The floes of the model reach tens of meters, far outside the range of the fit, and with that term a thick pack could never move.

Compact ice resists convergence but not divergence, as in the cavitating fluid of Flato and Hibler (1992). The model applies this as a limit: the ice that flows into a cell fills at most the room below `A_max` that the cell has after the outflow that its neighbors take. A neighbor can refuse a part of that outflow, so the room comes from passes, one for each cell of half a face of the grid and at least 8. A compact pack thus drifts freely over the same distance on each grid. A compact pack that is longer than that number of cells in the direction of its motion drifts more slowly than free drift, because the room does not reach its far end. The first pass counts no outflow, and each next pass counts the outflow that the neighbors took in the pass before. The take grows from pass to pass, so the share of a cell never goes above `A_max`, and compact ice cannot pile up against a coast. A cell sends at most its own ice in one step. An upwind step on the edges of the cells moves the share `A`, the volume `h`, the mass of the snow, and the temperature of the surface of the floes, so the volume and the snow are kept.

Ice that drifts into open water above `T_f` takes the heat of the air and the water above `T_f`, first for its snow and then for the ice, and the cell goes to `T_f`. If the heat melts all the ice and the snow, the water stays open. Otherwise, the upwind step leaves a film of ice ahead of a pack. A cell that the ice leaves mixes its air with the water under the ice, which is at `T_f`. Both rules keep the heat of the cell.

Sources: Brunette et al. (2022), Nansen (1902), Flato and Hibler (1992).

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

The albedo at the top of the atmosphere in each band comes from the single-layer model of Donohoe and Battisti (2011). One pass through the air and the clouds reflects a share `R` of the light and absorbs a share `A`. The rest goes through, and the reflections between the surface and the atmosphere repeat:

```
α_b = R + α_s,b (1 − R − A)² / (1 − α_s,b R)
```

The section "Star spectrum and two bands" weights the two bands. A cell takes `α = α_open + (α_cover − α_open) f`, with `f` the share of the cell under snow or sea ice. The albedo of the floes mixes the ice and its snow in the same way. The floes get darker as they melt. Over the last kelvin below the melting point, the albedo of bare ice drops linearly by up to 0.075 in both bands, and the albedo of the snow on the ice drops by up to 0.10 in the visible band and 0.15 in the near-infrared band. The drop stands for the melt ponds and the wet snow. The values are those of the sea ice of CCSM3, Briegleb et al. (2004), as the CICE 4.1 manual gives them for its option `ccsm3` (Hunke and Lipscomb 2010, pp. 27–28). `R` and `A` are the same in both bands.

The same single layer splits the light that a cell absorbs between the surface and the air. The surface absorbs `S (1 − R − A)(1 − α_s) / (1 − α_s R)` in each band, and the air absorbs the rest. The two parts add up to `S (1 − α_b)`.

The equation is Eq. 1 of Donohoe and Battisti, p. 4404, and the first term `R` is the atmospheric part of the planetary albedo, their Eq. 4 on p. 4405. `R_0 = 0.283` is the reflection at sea level at the cloud cover `c_0` of the section "Clouds", which gives it, and the reflection changes with the cloud cover of each step. `A_0 = 0.25` at sea level is tuned to the Earth preset. Donohoe and Battisti give a global atmospheric part of 0.262 from CERES, with a planetary albedo of 0.298, in their Table 2 on p. 4406. They give an absorption of about 25 % for each pass in the tropics and about 15 % at high latitudes, with still smaller values over the highest topography, on p. 4405.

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

Sources: Budyko (1969), Spiegel, Menou, and Scharf (2008), Donohoe and Battisti (2011), Stull (2017), Reeh (1991), Calov and Greve (2005), Essery (2006), Räisänen et al. (2014), Séférian et al. (2018), Briegleb et al. (2004), Hunke and Lipscomb (2010).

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

This is Eq. 3.88 of ECMWF (2021), p. 51, with a neutral profile. `z_2` is 2 m, and `z_n` is the height of the air. Tier 1 has no roughness lengths, so `w = 0.55` is tuned to the checks of the Earth preset. Over sea ice, the floes and the open water each give a surface air temperature, weighted by their shares. The humidity 2 m above a tile follows the same profile, `q_2m = q_a + (1 − w) E / c`, with the evaporation `E = c β (q_s − q_a)` and the exchange `c` of the tile. A high plateau absorbs sunlight on its ground, so its ground and its surface air are warmer than the free air at the same height.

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
| Drop of the albedo of melting bare ice and of melting snow on ice | 0.075 in both bands; 0.10 visible, 0.15 near-infrared | Briegleb et al. (2004), as Hunke and Lipscomb (2010), pp. 27–28, give it |
| Drift of the sea ice over the 10 m wind, and its angle | 2.0 %, 25° | Nansen (1902), about 2 % and 20° to 40°; `a_h` and `θ_h` of Brunette et al. (2022), Eq. 8, without its term of the thickness |
| Freezing point of sea water `T_f` | 271.35 K | Physical constant |
| Depth of the mixed layer `H_mix` | 50 m | Popp and Eggl (2017), p. 10 |
| Heat capacity of the ground `ρ_s c_s H_soil` | 2.1 × 10⁶ J/(m³ K) × 2 m | Allen et al. (1998), chapter 3, Eqs. 41 to 43 |
| Smallest thickness in the conduction through ice | 0.05 m | Numerical limit, so that thin ice does not conduct without bound |
| Relative humidity `RH` | 0.8 | Armour et al. (2019), p. 4 of the revised manuscript |
| `τ_0` | 0.23 | Tuned to the clear-sky OLR of CERES, NASA (2021) |
| `k_H2O`, `q_ref` | 0.25, 0.001 | Tuned with an earlier `τ_0` to an OLR of 239 W/m² at 288 K |
| Window band | 8 to 12 µm | Pierrehumbert (2010) |
| `C_s0`, `m` | 1.5 × 10⁻²² cm² molecule⁻¹ atm⁻¹, 6 | Röske et al. (2025) |
| `τ_O3` | 0.2 | Tuned, below the 18 W/m² of the other gases in Kiehl and Trenberth (1997) |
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
| `A_0` | 0.25 | Tuned to the checks of the Earth preset |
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

The air of tier 2 is a statistical-dynamical (SD) model. It gives the climate of each month from the heating, with no weather of single days. Every run simulates on a grid of 32 cells on each face.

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

The north wind at 10 m carries the Eulerian mean flux of the lower layer in the boundary layer: `v_10 = (v₂ h₂ + F_s / f) / (0.15 H)`. The east wind at 10 m is `c_s u₂`, because the wind slows in the surface layer. The log wind law `u(z) ∝ ln(z / z₀)` (Stull 1988) gives `c_s = ln(10 m / z₀) / ln(h / z₀)`. `h = 150 m` is the top of the surface layer, which is about the lowest 10 % of the boundary layer of 1.5 km (Stull 1988, Section 1.3). The roughness length `z₀` is 0.2 mm over the sea, so `c_s = 0.8`. Over land, `z₀` is 0.1 m, the value of farmland in the table of roughness lengths of Stull (1988), so `c_s = 0.63`. The law takes the same wind at `h` over land and over the sea. Over rough ground, the wind at `h` is slower than over the sea (the geostrophic drag law, Garratt 1992), so 0.63 is an upper bound. Only the zonal-mean east wind takes `c_s`. The jump of `c_s` at a coast gives a convergence of the wind, and thus a vertical speed in the section "Clouds". For an east wind of 10 m/s across a coast at the grid of 32, with cells of about 310 km, this speed is about 0.008 m/s. It depends on the grid. `v₂` is the residual wind, and `F_s / f = D ∂y ĥ` is the eddy flux of the depth with the sign reversed, so the surface flow of the Ferrel cell is poleward. Equatorward of the bound of the mixing length, this flux falls to 0 with `|f|`, as the form stress does. `0.15 H` is 1.5 km on the Earth.

The zonal model steps in sub-steps. Each sub-step is a three-stage Runge-Kutta step that keeps the total variation (Shu and Osher 1988).

The damped mode, which gives the wind and the pressure that vary with longitude, is solved with restarted GMRES (Saad and Schultz 1986), with one V-cycle as the preconditioner, to a relative residual of 10⁻⁶. The wind of the damped mode takes the gradient of `η` from a weighted least-squares fit of a quadratic to the cells around each cell (the 4 neighbors and the cells at the corners, 4 or, at a corner of the cube, 3). Its error is of second order on each cell. Its pressure at the ground is `ρ g′ η / 2`: under a rigid lid with no flow of the whole column, a rise `η` of the interface changes the pressure at the ground by `ρ g′ η h₁ / H`.

Sources: Gent and McWilliams (1990), Green (1970), Held (1975), Held (2000), Held and Larichev (1996), Held and Suarez (1994), Saad and Schultz (1986), Shu and Osher (1988), Stone (1972), Stull (1988), Vallis (2017).

### Humidity and evaporation

The air of each cell has the specific humidity `q`, in kg/kg. The column of air above a cell holds the water `C q`, in kg/m²:

```
C = ρ_a H_q m(z)
ρ_a = p_s / (R_d T_0)
```

`H_q = 2,400 m` is the scale height of water vapor. Hartmann (2016) gives about 2 km. `H_q` is tuned inside 1,500 to 2,500 m. `ρ_a` is the density of the air at sea level, the same in all cells. `m(z)` is the share of the mass of the air above the mean height `z` of the cell, from the section "Snow, ice, and albedo feedback". A high cell thus holds less water above it. The column of a cell does not change in time, so the water of the air is conserved. On the Earth, `C q` is 24 kg/m² at sea level with `q = 0.01`.

The winds carry the humidity, and the eddies mix it:

```
C ∂q/∂t = −∇·(ρ_a H_t m_e q u) + C K ∇²q + E − P
```

`u` is the surface wind of the step. `H_t = 820 m` is the depth of the air that the surface wind moves. The return flow above that air carries less water, so `H_t` is less than `H_q`. `H_t` is tuned to the runoff of the land of the Earth preset. `m_e` is the smaller `m` of the two cells of an edge. Only the air above both cells crosses the edge, so a plateau takes less water from the low ground beside it. `K` is the diffusivity of moist static energy of each hemisphere, from the section "Transport of moist static energy".

The transport is a first-order upwind step in flux form, so the water is conserved. The wind through an edge is the mean of the winds that the two cells reconstruct at the midpoint of the edge with their least-squares gradients. The convergence of the wind brings water to a cell. The sub-steps keep the outflow of each cell in one sub-step at most all of its water, with the mean wind of the month before. A sub-step never takes more than the water of a cell.

The diffusion is an implicit step of `∂q/∂t = K ∇²q`. The multigrid of the energy balance solves it in 3 V-cycles, from no change. The solve finds the change of one step, so 3 V-cycles are sufficient. This step does not keep the water exactly, because the column `C` differs between cells. After the step, one factor on `q` in all cells gives back the water of the air before the step.

Over the open water of a sea cell, the evaporation follows the bulk formula:

```
E = ρ_a C_E f_h sqrt(|u|² + w_g²) (1 − a) (q_s(T) − q)
```

`C_E = 1.3 × 10⁻³` is the bulk transfer coefficient of water vapor. DeCosmo et al. (1996) give a mean of 1.2 × 10⁻³ over the sea, with a spread of about 25 %. `w_g = 5 m/s` is the gust speed of the section "Ocean currents". `a` is the share of the cell under sea ice, and `T` is the temperature of the open water. `f_h` is the factor of the Humidity setting of the Air card: 0.5 for Drier, 1 for Earth-like, and 1.5 for Wetter. `f_h` multiplies `C_E`, so a wetter world evaporates more and rains more.

The ground of a land cell evaporates with the latent heat formula of tier 1, from the section "Energy balance of a cell":

```
E = (k_g / c_p) f_h β β_W (q_s(T_g) − q_z)
```

`k_g = ρ c_p C_H |U|` is the exchange constant of tier 1. `β = r_a / (r_a + r_s)` is the share of the evaporation of a wet surface with no resistance, with the resistance of the air `r_a = ρ_a c_p / k_g`, 90 s/m on the Earth, and the surface resistance `r_s = 70 s/m` of the reference crop of Allen et al. (1998), chapter 2, Eq. 5. Kelliher et al. (1995) give a largest surface conductance of about 20 mm/s for natural vegetation, or `r_s` of about 50 s/m, so 70 s/m is in the range of wet vegetation. On the Earth, `β` is 0.56. `β_W` is the wetness of the soil bucket of the section "Soil water and runoff". `T_g` is the temperature of the ground. `q_z` is the humidity at the height of the cell, from the section "Precipitation". The energy balance of the ground uses the same `β β_W` and the same `q_z` in its latent heat, so the ground pays for the water that it gives to the air. In the step of the temperature, `q` does not change with the temperature of the air. The moist static energy keeps the fixed relative humidity of tier 1.

The step takes the evaporation implicitly, so that a long step stays stable:

```
q' = (q + Δt a_E q_s − Δt P / C) / (1 + Δt a_E)
```

`a_E` is the factor of `q_s − q` in `E`, over `C`, so `E = C a_E (q_s − q')`. Over land, `E` takes at most the water of the bucket and the rain and the melt of the step. A negative `E` is dew.

The open water of a sea cell with no ice evaporates at most the equilibrium evaporation of Priestley and Taylor (1972):

```
E ≤ min(α ε / (1 + ε), 1) A / L_v
ε = (L_v / c_p) dq_s/dT
A = max(0, S_s + F_o)
```

`α = 1.26` is the factor of Priestley and Taylor (1972) for a wet surface. `ε` is the ratio `s / γ` of the slope of the saturation to the psychrometric constant, at the temperature of the water. Above about 30 °C, `α ε / (1 + ε)` is above 1, and the factor 1 keeps `L_v E` at most `A`. `S_s` is the light that the open water absorbs in the step. `F_o` is the heat that the currents, the diffusion of the mixed layer, and the convective mixing of the deep layer (Codron 2012, Sect. 2.3) bring to the cell in the step, from the section "Ocean currents". `F_o` is negative where the sea gives heat to its neighbors, so `A` is the energy budget of the surface with the heat divergence of the sea, and the sum of `A` over the sea is about the sum of `S_s`. The bound applies after the transport of the heat of the sea, and it takes the evaporation above the bound out of the humidity of the cell.

The equilibrium evaporation is the rate of a wet surface with little advection of dry air. The model uses it as an upper bound, not as the rate. `A` has no net infrared of the surface, because the open water shares the temperature of its air, so the model has no net infrared between them. `A` has no heat that the column stores or gives up, because the column loses most of its heat to space and to the transport of the air. The bound is thus looser than the equilibrium evaporation of the net radiation, and it does not bound the evaporation of a warming season. On the Earth preset, it bounds few steps of the sea cells. On a tidally locked Earth, it bounds the evaporation of the day side.

The ground of a land cell has the same bound, with `A = S_g`, the light that the ground absorbs in the step, and `ε` at the temperature of the air at the height of the cell. The bound applies twice. In the energy balance of the ground, a latent heat above `L_v` times the bound stays at that value, with no derivative by the temperatures. In the step of the water, the evaporation is at most the same bound, from the temperatures of the energy step. With no bound on the ground, the rain of the air heats the ground, and the ground gives the heat back as evaporation: on a tidally locked Earth at grid 16, the global `L_v P` is then above the light that the surface absorbs.

In the frame of the moist static energy, the latent heat of the evaporation of the sea goes into the air of the same cell. So the bound does not cool the surface. It keeps the air drier than the bulk formula would.

Sources: Manabe (1969), DeCosmo et al. (1996), Hartmann (2016), Priestley and Taylor (1972), Allen et al. (1998), Kelliher et al. (1995).

### Precipitation

Water falls when the air saturates. The wind that climbs a slope lifts the air, so the air saturates sooner:

```
P = min(C q_z / Δt, E(q_z − RH_P q_s', b) (1 − exp(−Δt / τ_P)) C / Δt)
q_z = q exp(−z / H_q)
q_s' = q_s(T_a) exp(−u·∇z_s c_oro τ_P / H_s)
H_s = q_s / (Γ dq_s/dT)
```

The humidity inside a cell spreads about its mean `q` in a triangular distribution of the half-width `b = γ q_s`, after Smith (1990). `E(x, b)` is the mean of the water above the threshold over the distribution, with `r = x / b`:

```
E = 0                          for r ≤ −1
E = b (1 + r)³ / 6             for −1 < r ≤ 0
E = b (r + (1 − r)³ / 6)       for 0 < r < 1
E = x                          for r ≥ 1
```

So a part of the cell rains while the mean humidity is below `RH_P q_s`, down to `(RH_P − γ) q_s`. Rosch et al. (2015) list the half-widths `γ q_s` of the schemes that scale the spread with `q_s`: `γ` is 0.075 to 0.1 near the ground and 0.15 to 0.3 in the free troposphere. The model takes `γ = 0.15`, the bottom of the range of the free troposphere, from the tuning.

In Smith (1990), the spread is about the saturation `q_s`, so condensation starts at a critical relative humidity `RH_c = 1 − γ`, which is 0.7 to 0.85. The model puts the spread about `RH_P q_s`, so its rain starts at a relative humidity of 0.56, below that range. `RH_P` and `γ` are both tuned.

`T_a = T_r − Γ z` is the free air at the mean height `z` of the cell. The humidity `q` of the model is the humidity of sea level, as its temperature `T` is. At the height of the cell, the humidity is `q_z`, with the scale height `H_q` of the column, from the section "Humidity and evaporation". Rain, clouds, the infrared, and the evaporation and latent heat of the ground all take `q_z`. The water of the column stays `C q`. The rain comes from the free troposphere. In the tropics, gravity waves remove the gradients of the temperature of the free troposphere, so that temperature changes little along a latitude (Sobel and Bretherton 2000, the weak temperature gradient). The approximation needs flows smaller than the deformation radius (Polvani and Sobel 2002). The rotation traps the gravity waves within the equatorial deformation radius `L = sqrt(c / β)` of the equator (Matsuno 1966; Gill 1980). So the temperature of the rain is a blend of a mean temperature `T̄` and the temperature `T` of the cell:

```
T_r = s T̄ + (1 − s) T
s = exp(−y² / 2L²),  L = sqrt(c / β),  β = 2Ω / a
```

`y` is the distance from the equator. `s` has the meridional shape of the equatorial Kelvin wave (Matsuno 1966). `c` is the speed of the internal gravity wave of the two layers of the section "Surface pressure and winds", at the reference temperature of the planet. On the Earth, `c = 78 m/s` and `L` is 16.6° of latitude, so `s` is 0.19 at 30° and 0.03 at 45°. A planet with no rotation takes `s = 1`.

Under the weak temperature gradient, the deep convection sets the temperature of the free troposphere, through the moist adiabat of the air that rises (Sobel and Bretherton 2000). The air over a cold surface without convection is warmer than the surface, for example over the night side of a tidally locked planet (Merlis and Schneider 2010). So `T̄` is the mean sea-level temperature weighted by the area and by the rain of the step before. The mean takes the bands of latitude with a weight that falls with the distance between the bands, on the scale of the deformation radius `L`. The share `s` limits the use of `T̄` to the latitudes within about `L` of the equator, where the approximation holds:

```
T̄ = Σ_j K_j Σ_{i in j} A_i P_i T_i / Σ_j K_j Σ_{i in j} A_i P_i
K_j = exp(−(y − y_j)² / 2L²)
```

`j` is a band of 2° of latitude, with the center `y_j`. `A_i`, `P_i`, and `T_i` are the area, the rain of the step before, and the sea-level temperature of cell `i`. The width of 2° of the bands is a numerical choice. With no rain within the deformation radius, `P_i` is 1. A planet with no rotation has one `T̄` for the whole planet. The cloud cover of the section "Clouds" takes the temperature `T` of the cell.

In a cold run of the Earth preset at 32, the share of the land below 10 mm a year is 0.85 %, and Beck et al. (2023) give 1.13 % on the same cells. On the tidally locked preset, the rain falls on the day side, and the night side is dry, as in Merlis and Schneider (2010). `τ_P = 2 h` is the time scale of rain. A step of the Earth is about a day, so nearly all the water above `RH_P q_s` falls in one step. `RH_P = 0.71` is tuned with `γ`, `H_q`, and `c_oro` to the Köppen score and the checks of the Earth preset. The Earth preset at 32 gives a global mean precipitation of 2.7 mm/day, and GPCP gives 2.7 mm/day (Adler et al. 2018).

A slope lifts the air by `u·∇z_s c_oro τ_P` in the time of the rain, and the saturation falls with the scale height `H_s` of `q_s` along the lapse rate `Γ`, which is about 2.4 km at 288 K. So only humid air rains on a slope, and dry air does not, as in the saturated upstream air of Smith and Barstad (2004). `z_s` is the mean height of the cells. Its gradient is the least-squares gradient of the grid. The air that leaves the slope has lost its water, so a rain shadow forms on the far side. Air that sinks on a lee slope warms along the same lapse rate, so the same formula raises its `q_s`, and the lee rains less. In the linear theory of Smith and Barstad (2004), the descent of the lee is the sink of the condensate.

The precipitation of a step comes from `q` at the start of the step. The rain of a step takes at most the water of the column.

Sources: Smith (1990), Rosch et al. (2015), Smith and Barstad (2004), Roe (2005), Adler et al. (2018), Sobel and Bretherton (2000), Polvani and Sobel (2002), Matsuno (1966), Gill (1980), Beck et al. (2023).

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

`r_o` is the bottom friction of the model of the circumpolar current of Gill (1968): his eddy viscosity `A` of 0.1 m²/s, as the friction `sqrt(A f / 2) / H` of a bottom Ekman layer. With `f` at 60° S, this is `6.3 × 10⁻⁷ s⁻¹ × 4000 m / H`. `H` is the depth of the sea at each edge of the grid of the gyres: the mean depth of the sea of the shallower cell, or of the sea cell on a coast. `H` is at least the depth of the bottom Ekman layer `sqrt(2 A / f)`, 40 m. A shallow strait, such as the Bering Strait, thus holds back the flow between two landmasses, and a shelf sea has weak gyres. With central differences, a layer narrower than half a cell oscillates (a cell Péclet number above 2, Patankar 1980). So `r_o` is at least `2Ω Δx / (2a)`, with `Δx` the mean width of a cell of the grid of the gyres.

Each landmass is an island with its own constant `ψ`, except the largest, which has `ψ = 0`. Two land cells that touch at a corner belong to one landmass, because the advection carries no water through a corner. The constant of an island comes from the circulation of the momentum equation around its coast (Pedlosky et al. 1997, Eq. 2.2). The pressure must be single-valued, so in a steady state the friction balances the wind around the coast:

```
∮ r_o ∂ψ/∂n ds = ∮ τ_w · t ds / ρ_w
```

The term of `f` drops out on the coast, because no water flows through it. The island rule of Godfrey (1989) is this condition in the limit of a thin western boundary layer. In the model, an island is one unknown, and its row is the sum of the rows of its cells times their areas. Water thus flows around Antarctica, and through the passages between the continents. A world with no land has no gyres.

The model solves the equation on the grid of the model. A sparse LU factorization without pivoting solves it. The operator does not change during a run, so the model factors it once at the start of the run, and each month takes two triangular solves. With the least friction above, the weights of the neighbors in each row are not positive and the diagonal is at least their sum, so the elimination without pivoting is stable (Golub and Van Loan 2013, section 3.4). A nested dissection orders the unknowns (George 1973). It splits the unknowns at the median of the coordinate with the largest spread, and puts the unknowns of one half that touch the other half after both halves. An island sits at the mean of the centers of its shore cells. A row with more than 16 entries, such as the row of a large island, comes last, as a dense row does in the ordering of Amestoy et al. (1996). The factorization is the up-looking method of Davis (2006) for Cholesky, which computes each row of `L` and the same column of `U` together. If a pivot is 0, or if the factors do not fit their memory, BiCGSTAB (the biconjugate gradient method, stabilized) with a Jacobi preconditioner solves the system instead, to a relative residual of 10⁻⁶, from the `ψ` of the month before. The solve uses the mean wind of each month, at the end of the month. The currents of a month drive the heat of the next month. The transport through each edge of a cell of the model is `ψ` at the start of the edge minus `ψ` at its end, as on the C grid of Arakawa and Lamb (1977). The transports of a cell thus sum to 0, and a western boundary current narrower than a cell keeps its full transport. `ψ` at a corner is the mean of the cells of the gyres near it, with weights that fall to 0 at the distance of one cell of the gyres. A corner on a coast takes the `ψ` of its land, so no water flows through a coast. Both cells of an edge use the same `ψ` at its corners. The upwind step thus keeps the heat exactly.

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

### Clouds

The cloud cover follows the relative humidity and the vertical motion, after Slingo (1987):

```
c = max(c_RH, c_conv)
c_RH = clamp((RH − RH_c) / (1 − RH_c), 0, 1)²
RH_c = RH_c0 − 0.1 tanh(w / 0.01 m/s)
w = u·∇z_s − H_bl ∇·u
c_conv = clamp(0.245 + 0.125 ln P, 0, 0.8)
```

`RH = q / q_s(T − Γ z)` is the relative humidity of the column, with the temperature `T` of the cell at its mean height `z`. `w` is the vertical speed at the top of the boundary layer. It comes from the climb of the wind over the slope and from the convergence of the wind in the boundary layer, of depth `H_bl = 1.5 km`. `P` is the precipitation of the step in mm/day, and `c_conv` is the convective cloud of Slingo. Rain keeps the relative humidity of the column below `RH_P`. `RH_c0 = 0.25` is thus lower than the critical humidity of a layer of Slingo. It is tuned to a cloud cover near the 0.66 of ERA5. The Earth preset gives a mean cloud cover of 0.59.

The clouds change the reflection of the air and the outgoing infrared at each step:

```
R = m(z) R_clear + R_c c
R_c = γ₁ τ_c / (1 + γ₁ τ_c),  γ₁ = 3 (1 − g) / 4
OLR = (1 − f_w(T)) σ T⁴ / (1 + 3(τ + Δτ_c c)/4) + (1 − c) f_w(T) σ T⁴ / (1 + 3τ_w/4) + c f_w(T_c) σ T_c⁴ / (1 + 3τ_w(T_c)/4)
T_c = T − Γ z_c
```

`R_c` is the reflection of a cloud that scatters and does not absorb, from the two-stream approximation of Eddington (Meador and Weaver 1980, Table 1), averaged over the angle of the sun. For a direct beam at the cosine `μ₀` of the zenith angle, Eq. 24 of Meador and Weaver gives `R(μ₀) = [γ₁τ_c + (γ₃ − γ₁μ₀)(1 − e^(−τ_c/μ₀))] / (1 + γ₁τ_c)`, with `γ₃ = (2 − 3gμ₀)/4`. Then `γ₃ − γ₁μ₀ = 1/2 − 3μ₀/4`, and its mean over the sky, weighted by `2μ₀`, is zero. Where `τ_c/μ₀` is large, `e^(−τ_c/μ₀)` is small, so the mean of `R(μ₀)` is `γ₁τ_c / (1 + γ₁τ_c)`. At `τ_c = 3.7`, the numerical mean is 0.2948, against 0.2939. A single beam at `μ₀ = 0.5` gives 0.382. The model uses the mean, because the sun of a step moves across the cell. The optical depth of a cloud is `τ_c = 3.7`, the global mean of ISCCP for July 1983 to June 1994 (Rossow and Schiffer 1999). The asymmetry factor of the droplets is `g = 0.85` (Hartmann 2016). So `R_c = 0.294`. `R_clear = 0.107` is the reflection of clear air at sea level, tuned to the checks of the Earth preset. Clear air reflects in proportion to its mass `m(z)` above the cell, as in the section "Snow, ice, and albedo feedback". The clouds of a cell are above its ground, so their part of `R` does not follow `m(z)`. Tier 1 takes the cloud cover `c_0 = 0.6`, so its `R_0 = R_clear + R_c c_0 = 0.283`.

In the window band, a cloud is black and emits at the temperature `T_c` of its top. Above the top, the ozone and the continuum of the vapor at `T_c` absorb. The tops are `z_c = 4,077 m` above the surface: the global mean temperature of the cloud tops of ISCCP is 261.5 K (Rossow and Schiffer 1999), 26.5 K below the global mean surface air of 288 K, and `Γ` is 6.5 K/km on the Earth. Outside the window band, the clouds add `Δτ_c c` to the optical depth of the gray air. `Δτ_c = 0.22` is tuned to the longwave cloud effect of CERES.

The Earth preset at 32 gives these global means at the top of the atmosphere, in W/m², against CERES EBAF Ed4.1 for July 2005 to June 2015, with the clear sky of the whole region (NASA 2021, Tables 2-1 and 4-1):

| Value | Model | CERES |
| --- | --- | --- |
| Clear-sky OLR | 265.0 | 265.9 |
| Clear-sky reflected light | 55.1 | 53.8 |
| Longwave cloud effect | 26.3 | 25.8 |
| Shortwave cloud effect | −47.0 | −45.3 |

The checks print these values.

Sources: Slingo (1987), Donohoe and Battisti (2011), Meador and Weaver (1980), Rossow and Schiffer (1999), Hartmann (2016), NASA (2021).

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

### Finishing step

The finishing step brings the monthly means of the simulation grid to the finishing grid of the quality setting, at the end of each month. It gives the surface air temperature, the precipitation, and the snowfall. It does not change the simulation. Each cell of the finishing grid is in one cell of the simulation grid, because the finishing grid has a power of two times the cells of the simulation grid on each face. A cell is land if most of its texels are land. Its height `z` is the mean height of its land texels.

The temperature is the temperature of the section "Lapse rate" at the center of the cell and at its height `z`.

The precipitation has three parts. The first part is the background field `P_bg`, the B-spline of the precipitation of the cells of the kind of the cell, as for the temperature. The second part is the orographic rain `P_oro` of the linear model of Smith and Barstad (2004):

```
P̂_oro(k, l) = C_w i σ ĥ(k, l) / ((1 − i m H_w)(1 + i σ τ_c)(1 + i σ τ_f))
σ = U k + V l
m² = (N_m² − σ²)(k² + l²) / σ²
C_w = ρ_v Γ_m / Γ
H_w = R_v T² / (L Γ)
```

`ĥ` is the Fourier transform of the heights, with the sea at 0. `(U, V)` is the monthly surface wind. Where `m²` is positive, the waves propagate, and `m` has the sign of `σ`. Elsewhere, the waves decay, and `m` is positive imaginary. `ρ_v = ρ_vs min(q / q_s, 1)` is the density of the water vapor of the air. `ρ_vs` is its density at saturation at the temperature `T` at sea level, from the saturation pressure of Bolton (1980), and `q` is the monthly humidity of the model. The model of Smith and Barstad assumes saturated air. `Γ` is the lapse rate of the model. `Γ_m` is the moist adiabatic lapse rate (Stull 2017):

```
Γ_m = g (1 + L r_s / (R_d T)) / (c_p + L² ε r_s / (R_d T²))
```

`r_s` is the mixing ratio at saturation. The moist buoyancy frequency `N_m` is the constant of Smith and Barstad (2004). The lapse rate of the model is fixed, so it gives no moist stability of its own.

The model solves the equation on tiles. Each face has 4 by 4 tiles. A tile has a core of a quarter of the face and a margin of 1.5 cores on each side, from the next faces where it passes the edge, so a tile is as wide as a face. The heights first lose their mean over the tapered cells, and a Hann window then takes them to 0 across the margin outside the band of the blend. The rain depends only on the slopes, so the mean changes nothing, and the taper of a plateau makes no slopes. The airflow term `1 / (1 − i m H_w)` has a long tail upwind and downwind, so the margin is wide.

The spectrum of the rain is multiplied by a Gaussian of one cell, `exp(−((k Δx)² + (l Δy)²) / 2)`. At these grids, each resolved wave is hydrostatic (`σ ≪ N_m`), and a step of the coast at the scale of a cell makes the spectral slope `i σ ĥ` ring with a period of 2 cells. The Gaussian has no negative lobes, so the rain does not ring. The wind, `T`, and `q` of a tile are the means over its core, by area. The mean wind is the mean of the wind vectors of the cells in 3-D, turned into the axes of the tile at its center. A tile with a wind below 0.5 m/s has no orographic rain.

The rain of two tiles blends linearly across the line between them, over a band of a quarter of the core on each side of the line. The rain of two faces blends in the same way across their edge. The rain of a face in its band beyond the edge comes from the tile at the edge. So a change of the wind from one tile to the next gives no step in the rain.

The third part makes the water budget. The weight of a cell is `w = max(P_bg + P_oro, 0.05 P_bg)`. The floor keeps some weight in each cell of the simulation grid that has rain, so no cell becomes a flat square. The finished precipitation of cell `i` is the weight times a smooth factor:

```
P̃_i = w_i F(x_i)
```

`F` is the B-spline of the factor `f_c` of each cell `c` of the simulation grid, over the cells of both kinds. At the start, `f_c = P_c / w̄_c`, where `w̄_c` is the mean weight over `c` by area. Six passes (`SMOOTH_PASSES`) then scale each factor by `P_c` over the mean of `P̃` over `c`, as in the smooth interpolation of Tobler (1979). Three scales end the step:

1. Each cell of `c` is scaled by `s_c = P_c / P̄_c`, bounded to 0.8 to 1.25. `P̄_c` is the mean of `P̃` over `c`, by area. If `P̄_c` is 0, each cell of `c` gets `P_c`.
2. Each cell is scaled by the B-spline of `b_c`, the total of `P` over the 3 by 3 cells of the simulation grid around `c` over the total of the rain of step 1 there, by area. At a corner of the cube, the 3 by 3 cells hold 8 cells, and each counts once.
3. All cells are scaled so that the total of the finished rain, by area, is the total of `P`.

The finishing step is a diagnostic. The water budget of the model stays on the simulation grid. A smooth field cannot keep the exact budget of a dry cell next to wet cells: the cell would become a square of no rain. Step 2 keeps the extra rain of such a cell in its neighborhood.

The bounds of step 1 hold only for the scale of step 1. Two cells next to each other with the scales 0.8 and 1.25 differ by a factor of up to 1.5625 at their edge after step 1. Steps 2 and 3 come after the cap, so no bound holds for the budget of one cell. The share of the cells within 25 % of their rain is a measure of a run, and the design gives it.

The precipitation of the simulation grid already has an upslope term at the scale of its cells, as the section "Precipitation" says. The rule keeps only the shape of `P_oro` inside each cell, so the orographic rain does not count twice.

The snowfall is `P_i` times the share of snow of the section "Rain and snow" at the finished temperature.

| Constant | Value | Source |
| --- | --- | --- |
| `τ_c`, `τ_f` | 1,000 s | Smith and Barstad (2004), who give 200 to 2,000 s |
| `N_m` | 0.005 1/s | Smith and Barstad (2004) |
| Bounds of step 1 (`CAP`) | 0.8 to 1.25 | Numerical choice |
| Passes of the smooth factor (`SMOOTH_PASSES`) | 6 | Numerical choice |
| Floor of the weight (`FLOOR`) | 0.05 of `P_bg` | Numerical choice |
| Calm wind (`CALM_M_S`) | 0.5 m/s | Numerical choice |
| Tiles, margin, and band | 4 by 4 tiles on a face, a margin of 1.5 cores, a band of a quarter of the core | Numerical choice |
| Width of the filter of the spectrum | 1 cell | Numerical choice |
| `R_v` | 461.5 J/(kg K) | Stull (2017) |
| `L` | 2.5 × 10⁶ J/kg | Stull (2017) |
| `ε` | 0.622 | Stull (2017) |

The source of Smith and Barstad (2004) is not yet checked against its full text.

Sources: Smith and Barstad (2004), Bolton (1980), Stull (2017), Tobler (1979).

### Constants of the water cycle

| Constant | Value | Origin |
| --- | --- | --- |
| `H_q` | 2,400 m | Hartmann (2016) gives about 2 km. Tuned |
| `H_t` | 820 m | Tuned to the runoff and the precipitation of the Earth preset |
| `C_E`, `w_g` | 1.3 × 10⁻³, 5 m/s | Within the spread of DeCosmo et al. (1996), and the gust speed of "Ocean currents" |
| `f_h` | 0.5, 1, 1.5 | The Humidity setting |
| `W_fc`, share of `W_fc` for a wet soil | 150 kg/m², 0.75 | Manabe (1969) |
| `τ_P` | 2 h | Shorter than a step, so the excess falls in one step |
| `RH_P` | 0.71 | Tuned with `γ`, `H_q`, and `c_oro` to the Köppen score and the checks |
| `γ` | 0.15 | The bottom of the range of the free troposphere in Rosch et al. (2015), after Smith (1990). Tuned with `RH_P` |
| `c_oro` | 1.5 | Tuned. 1 makes the time of the lift the time of the rain `τ_P` |
| `r_s` | 70 s/m | Allen et al. (1998); Kelliher et al. (1995) give about 50 s/m |
| Bounds of the `RH` of the infrared | 0.05, 1 | Numerical limit, and the saturation |
| Band of `T̄` | 2° of latitude | Numerical choice |
| Share `s` of `T̄` | `exp(−y² / 2L²)`, `L = sqrt(c / β)` | Sobel and Bretherton (2000), Polvani and Sobel (2002), Matsuno (1966), Gill (1980) |
| `RH_c0` | 0.25 | Tuned to the cloud cover of ERA5 |
| Change of `RH_c` with `w`, scale of `w` | 0.1, 0.01 m/s | After Slingo (1987) |
| `H_bl` | 1.5 km | The boundary layer of "Surface pressure and winds" |
| `c_conv` | `0.245 + 0.125 ln P`, at most 0.8 | Slingo (1987) |
| `c_0`, `R_clear` | 0.6, 0.107 | Tuned to the checks of the Earth preset |
| `τ_c`, `z_c`, `g` | 3.7, 4,077 m, 0.85 | Rossow and Schiffer (1999), Hartmann (2016) |
| `Δτ_c` | 0.22 | Tuned to the longwave cloud effect of CERES, NASA (2021) |
| `T_min`, `T_max` | −2 °C, 5 °C | Jolly, Nemani, and Running (2005) |
| `L_max` | 6 | The trees of BATS, Dickinson et al. (1993), Table 2, p. 21 |
| `τ_L`, `τ_c` | 21 days, 365 days | Tuned to the season of the leaves |
| Extinction of light in leaves | 0.5 | Monsi and Saeki (1953) |
| `α_can` | 0.05, 0.23 | Evergreen needleleaf trees of BATS, Dickinson et al. (1993), Table 2, p. 21 |

`β`, `H_t`, `RH_P`, `RH_c0`, and `R_clear` were tuned together, by a search of about 300 runs, against the checks of the Earth preset. The Earth preset gives a global mean precipitation of 2.5 mm/day and a mean cloud cover of 0.59.

### Constants of the experiments

An experiment can change only these constants, and only inside their ranges. A range with a source comes from that source. A constant marked tuned has no published range. Its range is the span of the experiments, chosen around its Earth value.

| Constant | Field of `Params` | Earth value | Range | Origin of the range |
| --- | --- | --- | --- | --- |
| `γ` | `rain_spread` | 0.15 | 0.15 to 0.3 | Rosch et al. (2015), after Smith (1990): 0.15 to 0.3 in the free troposphere, the `γ` of the model |
| `H_d` | `ocean_deep_m` | 350 m | 150 to 350 m | Codron (2012, Sect. 2.3) |
| `C_E` | `exchange` | 1.3 × 10⁻³ | 0.9 × 10⁻³ to 1.5 × 10⁻³ | Tuned. The range holds the values of DeCosmo et al. (1996) |
| The factor 3 of `D` | `eddy_factor` | 3 | 1.5 to 4.5 | Tuned |
| The width of the smoothing of `h2e` | `smooth_width` | 1.4 `L_R` | 0.7 to 2.1 `L_R` | Tuned |
| The distance of the breaking | `break_distance` | 3.5 `L_R` | 2 to 5 `L_R` | Tuned |
| `D_0` | `d0` | 0.88 × 10⁶ m²/s | 0.6 × 10⁶ to 1.2 × 10⁶ m²/s | Tuned. The range holds the value of Hwang and Frierson (2010), 1.06 × 10⁶ m²/s |
| `n` | `eddy_exponent` | 2.6 | 2 to 3 | Tuned. The range holds the value of Lu et al. (2022), 3 |
| `G_0` | `reference_gradient` | 6.3 × 10⁻⁶ K/m | 4 × 10⁻⁶ to 9 × 10⁻⁶ K/m | Tuned |
| `K_o` | `ocean_diffusivity` | 2.6 × 10³ m²/s | 1.3 × 10³ to 5.2 × 10³ m²/s | Tuned |
| The share of the heat of the currents | `current_heat` | 1 | 0.5 to 1 | Tuned. 1 carries all of it |
| `A_0` | `air_absorption` | 0.25 | 0.2 to 0.3 | Tuned |
| `A_max` | `max_ice_fraction` | 0.89 | 0.8 to 0.95 | Tuned |
| `RH` | `relative_humidity` | 0.8 | 0.7 to 0.9 | Tuned |
| `H_q` | `humidity_depth_m` | 2,400 m | 1,500 to 2,500 m | Tuned |
| `H_t` | `transport_depth_m` | 820 m | 500 to 2,000 m | Tuned |
| `RH_P` | `rain_humidity` | 0.71 | 0.7 to 0.9 | Tuned |
| `c_oro` | `orographic` | 1.5 | 0.5 to 1.5 | Tuned |
| `RH_c0` | `cloud_humidity` | 0.25 | 0.15 to 0.35 | Tuned |
| `c_0` | `mean_cloud` | 0.6 | 0.5 to 0.7 | Tuned |
| `Δτ_c` | `cloud_tau` | 0.22 | 0.15 to 0.3 | Tuned |

A change of `c_0` gives the reflection of the air again from `R_clear`, `c_0`, `τ_c`, and `g`.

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

### Stability of a run

A run is stable when the least-squares slope of its last 8 yearly means of the global temperature is below 0.02 K per year. The limit and the length of the fit are our choice.

## Diagnostic climate

The diagnostic climate gives the twelve monthly means of a planet with no time steps. It runs in stages, and each stage takes the results of the stages before it. The energy balance gives the temperature. The air masses give the continentality. The temperature gives the pressure and the wind, the wind gives the currents, and all of them give the water. The water and the clouds feed back to the temperature in the next round. The model runs 5 rounds, and each field that feeds back takes half of its change in each round.

The insolation of a month is the mean of the insolation of the section "Insolation" over 6 parts of the month. `μ̄` is the cosine of the zenith angle of the sun in a month, as a mean over the day, weighted by the light. `T_0` is the global mean surface temperature of the gray balance of the section "Gray atmosphere". `T_f = 271.35 K` is the freezing point of sea water.

The settings come from published papers and from ERA5. A setting with a published range is fitted within that range. The fit makes the climate classes of the Earth preset agree with the classes of Beck et al. (2023) on each continent and in 12 regions, with equal weight for each. The tables give the range, its source, and the fitted value. A setting marked tuned has no published value. Each ERA5 value comes from the monthly means of 2008 to 2010 (Hersbach et al. 2020).

### Seasonal energy balance

Each cell has two layers: the air and the surface. The surface is the mixed layer of the sea or the ground. The air radiates and diffuses heat, and the surface exchanges heat only with the air. The temperatures are a mean and two harmonics of the year, after North and Coakley (1979) and North et al. (1981). For each harmonic `n` from 0 to 2:

```
(B + i n ω C_a) T_a,n − ∇·(D ∇T_a,n) + C_a u·∇T_a,n + γ (T_a,n − T_s,n) = F_a,n
i n ω C_s T_s,n + γ (T_s,n − T_a,n) = F_s,n
```

`ω` is the angular rate of the year. `A + B T` is the line of the outgoing infrared of the section "Gray atmosphere", about `T_0`. `C_a` is the heat capacity of the air of the section "Heat capacity". `C_s` is the heat capacity of the ground on land. On the sea, it is the heat capacity of the mixed layer of the depth `h` of the section "The sea of the diagnostic climate". Ice parts the surface from the water (Wagner and Eisenman 2015). So the yearly share of sea ice moves `C_s` toward the heat capacity of the ground. Each harmonic has one sparse factorization. The monthly mean of harmonic `n` is its value at the middle of the month times `sin(π n / 12) / (π n / 12)`.

The diffusivity is the one of the section "Transport of moist static energy", with a part for the Hadley cells. Inside the edge `φ_H` of the Hadley cells, the mean circulation carries heat as well as the eddies (Trenberth and Stepaniak 2003). Its share falls to zero at the edge, where the eddies carry all the heat (Held and Hou 1980):

```
D = D_0 (p_s / p_0) (Ω_0 / Ω)² (1 + h_m cos²(π φ / 2φ_H) / cos²(π 15° / 2φ_H))
```

The factor `(Ω_0 / Ω)²` is at most 100. Outside `φ_H`, the last factor is 1. `u` is the yearly mean east wind of the round before. It carries the heat of the air along the circles of latitude (Seager et al. 2002). The heat of the mean meridional flow is in the diffusion, because a surface wind has no return flow aloft.

The surface exchange `γ` is the local bulk exchange of a surface that evaporates at the potential rate (Penman 1948, and Garratt 1992, chapter 3). The air is held fixed in it:

```
γ = ρ C_H |U| (c_p + L dq_s/dT) + 4 σ T_g³
```

`ρ c_p C_H |U| = 13.7 W/(m² K)` is the ground exchange of tier 1. `T_g = T_s − Γ_s z` is the temperature of the ground at its mean height `z`, with the lapse rate `Γ_s` of the air over the ground. The operator takes the yearly mean of `γ` in each cell. The difference of the monthly `γ` from that mean goes to the right side as a correction. 8 passes of the albedo and of the correction converge them, and each pass takes 0.7 of the change.

The sunlight that a cell absorbs, `S = Q (1 − α_p)`, and the infrared that its clouds hold back force the surface. The yearly mean of `S` passes on to the air. So the exchange is linear about the state where the surface gives up the sunlight that it takes in. `F_a,0` is the yearly mean of `S` less `A`, and `F_s,n` holds the harmonics of `S` and the heat of the sea. The infrared of the clouds is the cloudy longwave of the section "Clouds" (Ramanathan et al. 1989). It takes the cloud cover `c` of the cell and the ground temperature. The longwave at the mean cloud cover `c_0` is taken off.

The planetary albedo comes from the adding method for the layers above the surface (Liou 2002, section 3.5):

```
α_p = c α(r_c ⊕ R, r̄_c ⊕ R̄) + (1 − c) α(R, R̄)
α(r, r*) = r + (1 − r − A↓)(1 − r* − A↑) α_s / (1 − r* α_s)
x ⊕ y = 1 − (1 − x)(1 − y)
```

`r` is the reflectance for the sunlight, and `r*` is the reflectance for the diffuse light from below. The clear air reflects `R = 0.28 / (1 + 6.43 μ̄) + R_aer` of the sunlight and `R̄ = 0.0685 + R_aer` of the light from below (Lacis and Hansen 1974, Eqs. 18 and 19). Water vapor and ozone absorb `A↓` on the path of the sunlight and `A↑` on the diffuse path up (Lacis and Hansen 1974, Eqs. 14, 15, and 17):

```
A = A_wv(y M) + A_oz(x M)
A_wv(y) = 2.9 y / ((1 + 141.5 y)^0.635 + 5.925 y)
A_oz(x) = 0.02118 x / (1 + 0.042 x + 0.000323 x²) + 1.082 x / (1 + 138.6 x)^0.805 + 0.0658 x / (1 + (103.6 x)³)
```

`y` is the column water of the round before, in cm, and `x` is the ozone column, in cm. The path `M` is `35 / sqrt(1224 μ̄² + 1)` for the sunlight and 1.66 for the diffuse light (Lacis and Hansen 1974).

A cloud reflects by the Eddington solution for a layer that does not absorb (Shettle and Weinman 1970). A cloud thus reflects more of a low sun:

```
r_c(μ) = (x + (2/3 − μ)(1 − exp(−τ / μ))) / (4/3 + x),  x = (1 − g) τ
r̄_c = ∫₀¹ r_c(μ) 2μ dμ
```

`g` is the asymmetry factor of cloud drops. A share `s_low` of the clouds has low tops. The low clouds and the high clouds each have an optical depth `τ`. It gives the albedo `α_c` of each at the mean `μ̄` of the planet, weighted by the light.

The albedo `α_s` of the surface:

- Land without snow has `α_plant + d (α_bare − α_plant)`, with the yearly mean dryness `d` of the section "Water of the diagnostic climate". Plants cover the ground that is wet through the year, and dry ground is bare.
- The share of land under snow is `clamp((1 − T) / 6, 0, 1)`, with the ground temperature `T` in °C. It moves the albedo toward `α_snow`.
- Land with its warmest month below 0 °C is an ice sheet with the albedo `α_sheet`.
- Open water has `0.026 / (μ̄^1.7 + 0.065) + 0.15 (μ̄ − 0.1)(μ̄ − 0.5)(μ̄ − 1)` (Briegleb et al. 1986). The share of sea ice moves it toward the albedo of sea ice of the section "Snow, ice, and albedo feedback".

| Constant | Value | Source |
| --- | --- | --- |
| `D_0` (`diffusion`) | 0.58 W/(m² K) | North et al. (1981) give 0.649, and Wagner and Eisenman (2015) give the range 0.40 to 0.66. Fitted |
| `h_m` (`hadley_mixing`) | 2 | Trenberth and Stepaniak (2003), about 2 at 15° |
| `α_c` of high and low clouds (`cloud_albedo`, `low_cloud_albedo`) | 0.3325, 0.3375 | Fitted within 0.30 to 0.36. The pair gives the Earth the planetary albedo 0.291 of Loeb et al. (2018) |
| `s_low` | 0.6 | Tuned |
| `g` | 0.85 | Hansen and Travis (1974) |
| `R_aer` | 0.02 | Fitted to the clear-sky albedo of ERA5. It is near the clear-sky direct effect of the aerosol of the Earth, about 6 W/m² (Bellouin et al. 2005) |
| Ozone column | 0.3 cm | 300 Dobson units, about the global mean of the Earth. Not yet checked against a source |
| `α_plant`, `α_bare` | 0.13, 0.35 | The forest of the Amazon (Culf et al. 1995), and the deserts of North Africa and Arabia (Tsvetsinskaya et al. 2002) |
| `α_snow` (`land_snow_albedo`) | 0.56 | Moody et al. (2007) give 0.36 to 0.58 for the regions at 60 to 75° N. Fitted |
| `α_sheet` (`ice_sheet_albedo`) | 0.82 | Kuipers Munneke et al. (2008) give 0.77 to 0.88 for clear sky over Antarctica. Fitted |
| `Γ_s` (`surface_lapse`) | 5 K/km | Barry (2008, chapter 2), Rolland (2003), and Kattel et al. (2013) give 4.5 to 5 K/km. The slopes heat the air on them |
| Range of the snow cover | 1 °C to −5 °C | Tuned |
| Harmonics | 2 | Numerical choice |
| Passes of the albedo, share of a pass (`albedo_rounds`, `albedo_relax`) | 8, 0.7 | Numerical choice |

Sources: North and Coakley (1979), North et al. (1981), Wagner and Eisenman (2015), Trenberth and Stepaniak (2003), Held and Hou (1980), Seager et al. (2002), Penman (1948), Garratt (1992), Ramanathan et al. (1989), Liou (2002), Lacis and Hansen (1974), Shettle and Weinman (1970), Hansen and Travis (1974), Briegleb et al. (1986), Loeb et al. (2018), Bellouin et al. (2005), Culf et al. (1995), Tsvetsinskaya et al. (2002), Moody et al. (2007), Kuipers Munneke et al. (2008), Barry (2008), Rolland (2003), Kattel et al. (2013).

### Air masses

The air masses give the continentality. The surface wind carries the air, and the air takes on the temperature of the surface below it over the time `τ`. This is the change of an air mass over a surface of another temperature (Garratt 1992, chapter 3):

```
A / τ + u · ∇A = θ / τ
θ = T_g + (g / c_p) z − (1 − f_ice) ΔT_sea
```

`θ` brings the ground temperature `T_g` to sea level at the dry lapse rate, so air that comes down from a plateau is warm. `f_ice` is the share of sea ice. Upwind sweeps solve the equation, until no cell changes by more than 0.01 K, or for 200 sweeps. The air temperature of a cell is `A − (g / c_p) z`. `τ` is `τ_sea` over the sea. Over land, it goes from `τ_dark` to `τ_sun`, linear in the monthly insolation from `S_*/10` to `S_*/5`. `S_*` is the flux of the star at the semi-major axis.

The air over open water is colder than the water by `ΔT_sea`. The sensible heat of the sea and the heat that the subcloud layer entrains at its top balance the radiative cooling of the layer:

```
ρ c_p C_H U ΔT_sea (1 + e) = ρ c_p h_sub Q_r
U = |u| / s_w + w_g
```

`C_H` is the coefficient `C_E` of the section "Constants of the water cycle". `s_w` is the ratio of the surface wind to the wind of the friction layer. `w_g` is the gust speed of the section "Water of the diagnostic climate".

| Constant | Value | Source |
| --- | --- | --- |
| `τ_sea`, `τ_sun`, `τ_dark` (`air_sea_days`, `air_sunlit_days`, `air_dark_days`) | 1, 0.5, 4 days | Tuned |
| `h_sub` | 600 m | The subcloud layer over the sea (Betts and Ridgway 1989) |
| `Q_r` | 2 K/day | The radiative cooling of the clear lower troposphere (Manabe and Strickler 1964) |
| `e` | 0.2 | Tennekes (1973), and Stull (1988, chapter 11) |
| Sweeps (`air_sweeps`) | 200 | Numerical choice |

Sources: Garratt (1992), Betts and Ridgway (1989), Manabe and Strickler (1964), Tennekes (1973), Stull (1988).

### Pressure and wind of the diagnostic climate

The pressure and the wind of each month come from the temperature, with no equations of motion. The temperature that drives them is `θ = T + (g / c_p − Γ_s) z`, the warmth of the air above each cell at the dry lapse rate. `T` is the sea-level temperature. The smoothing `(1 − L_R² ∇²) θ̃ = θ` spreads it over the Rossby radius:

```
L_R = N H_s / (2 Ω sin 45°),  H_s = R_d T_H / g
```

`θ̄` is the zonal mean of `θ̃` in bands of 2° of latitude, linear between the centers of the bands. A band holds at least half a cell to each side.

The edge of the Hadley cells is where the wind of a ring that keeps its angular momentum becomes baroclinically unstable (Held 2000):

```
φ_H = s_H (g H Δ_v / (Ω a)²)^(1/4),  Δ_v = (g / c_p − Γ) H / T_H
```

`H` is the height of the tropopause, and `Γ` is the lapse rate of the planet. `φ_H` is at most 1.2 rad. The edge depends on the stability, not on the contrast to the pole, so both hemispheres have the same width. The subtropical highs move with the seasonal shift of the crest of the zonal-mean heating (Lindzen and Hou 1988):

```
φ_high = ±φ_H + s_shift (φ_c − φ_c,year)
```

`φ_c` is the crest of `θ̄` within 40° of the equator: the mean latitude of the bands within 1 K of the largest value, weighted by their excess over that level. `φ_c,year` is the crest of the yearly mean. The heat transport of the sea gives the crest a yearly offset and leaves the yearly edges symmetric (Marshall et al. 2014). The highs are at most at 80°. The subpolar lows stay at `±(φ_H + φ_F)` through the year, because the storm tracks move little (Trenberth 1991).

Between the two highs, the pressure follows the temperature of the boundary layer (Lindzen and Nigam 1987), with a linear part that meets the highs:

```
p = p_S + s (p_N − p_S) − κ (θ̄ − θ̄_max),  s = (φ − φ_high,S) / (φ_high,N − φ_high,S)
p_h = p_high S_h + κ (θ̄(φ_high,h) − θ̄_max)
```

`θ̄_max` is the largest `θ̄` between the highs. Poleward of a high, `p` is a cosine between the knots of the table below, as in the section "Surface pressure and winds":

| Knot | Latitude | Pressure |
| --- | --- | --- |
| Subtropical high | `φ_high` | `p_high S_h` |
| Subpolar low | `±(φ_H + φ_F)` | `−p_low s_b^2 S_low,h s_sea / s̄_sea` |
| Pole | 90° | `p_polar S_h` |

The belts follow the contrast of each hemisphere in proportion, `S_h = c_h / c_ref`, so the summer hemisphere gives air to the winter one. `c_h = (θ̄_warm − θ̄_pole) / θ̄_warm` is the contrast from the warmest band to the mean poleward of 60°. The storm tracks keep most of their strength through the year (Trenberth 1991). So the depth of a low follows the contrast of the year, `S_low,h = (c_year,h / c_ref)^n_low`. The depth grows with the share of sea `s_b` within 0.15 rad of the latitude of the low. The storm tracks and their mean lows lie over the sea (Hoskins and Valdes 1990). So the low keeps its zonal mean and follows the share of sea `s_sea` around each cell, smoothed over `L_sea`. `s̄_sea` is the zonal mean of `s_sea`. Where `s̄_sea` is below 0.05, the ratio is 1.

The subtropical highs are stronger over the sea. Within 15° of a high, the pressure gets `p_ocean cos²(π d / 2) (s_sea − s̄_sea) S_h`, with `d = (φ − φ_high) / 15°`.

Air that is warm for its latitude has low pressure, and cold air has high pressure (Lindzen and Nigam 1987):

```
p_T = −κ_T (θ̃ − θ̄)
```

`κ_T = κ` over the sea. Over land with a warm anomaly, `κ_T = κ clamp((T_g − 15 °C) / 20 K, 0, 1) (1 + b_heat)`. Over land below −25 °C with a cold anomaly, `κ_T = κ (1 + b_cold)`.

Deep convection holds the tropical troposphere on the moist adiabat of the surface air. This is convective quasi-equilibrium (Arakawa and Schubert 1974, and Emanuel et al. 1994). A parcel of the surface air of the round before rises on the dry adiabat to its condensation level. Above that level, it rises on the moist adiabat `Γ_m` of the section "Finishing step". Its warmth projects onto the lowest baroclinic mode, with the surface pressure of Gill (1982, section 6.11):

```
T_m = (2 / H) ∫₀^H T'(z) sin(π z / H) dz
p_D = −ρ g H T_w / (π T_H)
```

`T'` is the departure of the parcel from the fixed profile `288.15 K − 6.5 K/km z`. Below the ground, `T'` is the departure at the surface. Weak gradients of temperature hold the free troposphere of the tropics at the moist adiabat of the sea that convects (Sobel and Bretherton 2000). The reference `T_m,ref` is the mean `T_m` of the sea between the highs that is warmer than 27.5 °C (Graham and Barnett 1987). `T_w` is `max(T_m − T_m,ref, 0)` between the highs, smoothed over `L_R`, because gravity waves spread the warmth of the free air (Bretherton and Smolarkiewicz 1989). Its global mean is taken off, so the mass of the air stays the same.

The thermal part `p_T + p_D` is the forcing `p_eq` of the steady response of the lowest baroclinic mode (Gill 1980). The layer relaxes to `p_eq` at the rate `ε`, and its mass converges at the speed `c` of gravity waves:

```
ε (p − p_eq) = −ρ c² ∇·u,  ε = r,  c = N H / π
```

`u` is the wind of the friction law below. The response spreads over `c / sqrt(r² + f²)`, and the change of `f` with latitude moves it west. The mode of a troposphere of uniform stability moves at `c` (Gill 1982, section 6.11).

The inflow of a dry heat low rises and returns within the mixed layer, which is well mixed in its humidity. So it converges no water (Rácz and Smith 1999, and Parker et al. 2005). The share `d` of the heat low over land is dry, with the dryness `d` of the ground. Over land, the share `d` of the deep low is also dry. The Gill response of the dry part gives the wind `u_dry`, which the water stage uses.

The surface wind balances the pressure force, the Coriolis force, and a linear friction:

```
u = s_w (−r ∇p + f k × ∇p) / (ρ (r² + f²))
u_× = −s_w r ∇p / (ρ (r² + f²))
```

`u_×` is the part across the isobars. A change of the friction converges the air, and the pressure spreads the convergence over the Rossby radius (Gill 1982, chapter 7). So the friction follows the share `l` of land smoothed over `L_R`, `r_0 = r_sea + l (r_land − r_sea)`.

The turbulent form drag of small hills adds to the friction of land (Beljaars et al. 2004):

```
r = r_0 + C U / h_f,  U = |∇p| / (ρ sqrt(r² + f²))
C = α_d C_md C_corr 2.109 a₂ ∫ exp(−(z / 1500 m)^1.5) z^−1.2 (U(z) / U)² dz
```

Bisection solves for the speed `U` of the friction layer of depth `h_f`. `U(z) / U` is the log profile over the roughness `z_0,land` up to `h_f`. The constants are Eqs. 3.57 to 3.59 of ECMWF (2016). The spectrum of the heights below the grid is `a₁ k^n₁`. So the structure function at the lag `L_t` of two texels is `D(L_t) = 2 a₁ L_t^(−n₁−1) J`, with `J = −Γ(n₁ + 1) cos(π (−n₁ − 1) / 2)`. `D(L_t)` is the mean squared difference of the heights of adjacent texels in the cell, and `a₂ = a₁ k₁^(n₁ − n₂)`.

Stable air below the dividing streamline `Δh − U/N` cannot climb a step of the height `Δh` (Sheppard 1956, and Smith 1979). A step is a face to a cell that is more than 100 m higher. Each cell takes the step that is nearest in units of the reach `L_b = b N Δh / sqrt(f² + r²)`. The cell must be on the low side of the face. Its weight is `w_b = exp(−d / L_b)`. The blocking reaches upstream over `N Δh / f` (Pierrehumbert and Wyman 1985). The friction `r` in `L_b` follows the spread of the Gill response. Where the wind heads into the step, the share `w_b (1 − Fr)⁺ cos θ` of the wind, with `Fr = U_n / (N Δh)`, takes the flow along the step. That flow balances the pressure force along the step with the friction, `u_s = −s_w (∂p/∂s) / (ρ r)`.

The wind of the friction layer falls on the log profile over the land roughness to the blending height `z_b`. Below it, the 10 m wind of land is the wind of open terrain, as ERA5 defines it (ECMWF 2016, section 3.10 and Eq. 3.91). The sea follows the log profile from the top of the layer. The 10 m wind of land is the 10 m wind of the sea times:

```
[ln(z_b / z_0,land) / ln(h_f / z_0,land)] [ln(10 m / z_0,open) / ln(z_b / z_0,open)] / [ln(10 m / z_0,sea) / ln(h_f / z_0,sea)]
```

The ratio applies to the output only. The other stages use the wind of the sea law.

| Constant | Value | Source |
| --- | --- | --- |
| `N` (`buoyancy`) | 0.01 1/s | Tuned |
| `T_H` (`scale_temperature_k`) | 280 K | Tuned |
| `H` (`tropopause_m`) | 15 km | The tropopause of the section "Surface pressure and winds" |
| `s_H` (`hadley_scale`) | 0.99 | The crest of the zonal-mean sea-level pressure of ERA5 is at 32.7° to 33.4°, which gives 0.96 to 0.99. Fitted |
| `s_shift` (`hadley_shift`) | 0.18 | From January to July, the crests of ERA5 move 5.4° in the north and 6.4° in the south. The warm crest of the model moves about 29°. This gives 0.18 to 0.24. Fitted |
| `φ_F` (`ferrel_deg`) | 32° | The trough of ERA5 at 65 to 66° S, less the edge, gives 30 to 36°. Fitted |
| `p_high`, `p_polar` (`high_hpa`, `polar_hpa`) | 8 hPa, 5 hPa | Tuned |
| `p_low` (`low_hpa`) | 40 hPa | The trough of ERA5 at 65 to 70° S is 30 to 35 hPa below the highs, which gives 30 to 45 hPa. Fitted |
| Power of `s_b` (`low_sea_power`) | 2 | Tuned |
| `n_low` (`low_contrast_power`) | 0.5 | Below 1, because the storm tracks change little through the year (Trenberth 1991). Fitted within 0 to 1 |
| `c_ref` (`reference_contrast`) | 0.15 | About the contrast `Δ_h` of the Earth, from the section "Surface pressure and winds" |
| `p_ocean`, width of the ocean highs (`ocean_high_hpa`, `high_width_deg`) | 6 hPa, 15° | Tuned |
| `L_sea` (`sea_share_m`) | 1,500 km | Tuned |
| `κ` (`thermal_hpa_per_k`) | 1 hPa/K | The zonal means of the sea-level pressure of ERA5 between the highs, in both hemispheres in January and in July |
| `b_heat`, `b_cold` (`heat_low_boost`, `cold_high_boost`) | 1, 0.7 | Tuned |
| Range of the heat lows, limit of the cold highs | 15 to 35 °C, −25 °C | Tuned |
| Temperature of the sea that convects | 27.5 °C | Graham and Barnett (1987) |
| `r_sea` (`friction_sea`) | 2.325 × 10⁻⁵ 1/s | Stevens et al. (2002) and Held and Suarez (1994) give 1.16 × 10⁻⁵ to 3.5 × 10⁻⁵ 1/s. Fitted |
| `r_land` (`friction_land`) | 5 × 10⁻⁵ 1/s | Tuned |
| `s_w` (`surface_wind`) | 0.8 | Tuned |
| `h_f` (`layer_m`) | 1,000 m | The friction layer (Stull 1988, section 1.1) |
| `z_b` (`blend_m`) | 40 m | ECMWF (2016), Eq. 3.91 |
| `z_0,land` (`roughness_land_m`) | 1 m | Land mixes forests (2 m) and crops and grass (0.2 to 0.5 m). The rough parts set its drag (ECMWF 2016, Table 8.3 and section 3.10) |
| `z_0,open` (`roughness_open_m`) | 0.03 m | Open terrain, ECMWF (2016), Eq. 3.91 |
| `z_0,sea` (`roughness_sea_m`) | 1.65 × 10⁻⁴ m | `α_Ch u*² / g` with `α_Ch = 0.018` (ECMWF 2016, Eq. 3.26) and `u* = 0.3 m/s` |
| `α_d`, `C_md`, `C_corr` | 35, 0.005, 0.6 | ECMWF (2016), Eq. 3.58. `α_d` is tuned in that model |
| `n₁`, `n₂`, `k₁` | −1.9, −2.8, 0.003 1/m | ECMWF (2016), Eq. 3.58 |
| `b` (`barrier_reach`) | 1 | The deformation radius of Pierrehumbert and Wyman (1985) |
| Least height of a step | 100 m | Numerical choice |

Sources: Held (2000), Held and Hou (1980), Lindzen and Hou (1988), Lindzen and Nigam (1987), Marshall et al. (2014), Trenberth (1991), Hoskins and Valdes (1990), Arakawa and Schubert (1974), Emanuel et al. (1994), Sobel and Bretherton (2000), Graham and Barnett (1987), Bretherton and Smolarkiewicz (1989), Gill (1980), Gill (1982), Rácz and Smith (1999), Parker et al. (2005), Beljaars et al. (2004), ECMWF (2016), Sheppard (1956), Smith (1979), Pierrehumbert and Wyman (1985), Stevens et al. (2002), Held and Suarez (1994), Stull (1988).

### The sea of the diagnostic climate

The gyres of the section "Ocean currents" give the currents and the Ekman upwelling `w` of each month, from the wind of that month.

A current brings water from another latitude, and the water keeps part of the zonal-mean temperature of the latitude that it comes from. The model traces each sea cell back along the yearly mean current, in steps of 100 km. The trace stops at the length `L_trace` or at land:

```
ΔT_cur = w_trace (T̄_sea(φ_source) − T̄_sea(φ))
w_trace = (1 / n) Σ min(|u| / u_fade, 1)
```

`T̄_sea` is the zonal mean of the yearly sea temperature, and `n` is the number of steps. `ΔT_cur` less its zonal mean heats the mixed layer by `k_cur γ ΔT_cur (1 − f_ice)`. The heat of each band of latitude has a sum of zero, so the currents move heat and make none.

The Ekman upwelling brings up the thermocline water that the subtropical cells subduct under the highs (McCreary and Lu 1994). So the upwelled water has the yearly zonal-mean temperature `T_sub` of the sea at the latitude of the highs:

```
F_up = C_o w min(T_sub − T_s, 0)
```

`C_o` is the heat capacity of the mixed layer of tier 1. The cells give the heat back to the sea from 10° to the highs, in proportion to the Ekman downwelling. Their heat transport converges there (Klinger and Marotzke 2000).

An overturning carries the heat `P_ot` to the sea poleward of 40°, in each hemisphere with no channel around the pole. A channel is a band of 1° of latitude between 35° and 75° that is all sea. The heat goes to each sea cell in proportion to:

```
exp(−d / L_ot) clamp((|φ| − 40°) / 15°, 0, 1) w_gate (1 − f_ice)
```

`d` is the distance by sea from the polar sea, poleward of `φ_pole`. The warm water reaches the polar sea through the gateways, and the deep water forms in the basin with the open gateway (Ferreira et al. 2010). So each basin between 40° and `φ_pole` gets the weight `w_gate`. It is the width of the gateway of the basin to the polar sea over the width of the widest gateway. The polar sea has `w_gate = 1`, and inside it `d` is the distance from the gateways. The open sea of the whole planet gives up the same heat, because under ice the heat melts ice (Wagner and Eisenman 2015). The deep water has the coldest monthly temperature of the sea, at least `T_f`. It is a mean over the cells where the overturning gives up its heat, with the same weights.

The share of sea ice of a month is `clamp((T_f + 1 K − T_s) / 4 K, 0, 1)`, and at least the share of ice that lasts through the summer. Ice lasts where the winter growth is more than the summer melt, about where the yearly mean surface is below freezing (Thorndike 1992). A fresh surface layer holds the warm deep water down (Aagaard et al. 1981). Where the sea upwells, the winter convection mixes the heat of the deep water up. So the ice melts each summer (Gordon 1981, and Martinson 1990). The share that lasts falls to zero at the heat `F_last`:

```
f_last = s_strat clamp((T_f + 1 K − T̄_s) / 4 K, 0, 1)
s_strat = clamp(1 − C_o w̄⁺ (T_deep − T_f)⁺ / F_last, 0, 1)
```

`T̄_s` is the yearly mean surface temperature, and `w̄` is the yearly mean upwelling. Under the ice, the upwelling brings the deep water, which melts the ice from below (Martinson 1990). The mixed layer gets `C_o w̄⁺ (T_deep − T_f)⁺` times the yearly mean share of ice. The lasting ice has the albedo of ice all year. In summer, its surface stays at the melting point, 273.15 K (Maykut and Untersteiner 1971). The energy balance takes the melt that holds it there out of the surface. In the cold months, the melt comes back as the heat of the water that freezes onto the base of the ice. It comes back in proportion to `(273.15 K − T_s)⁺`.

In a month that the sea gains heat, the wind mixes the layer down against the buoyancy of the heat. The depth of the mixed layer is (Kraus and Turner 1967, and Niiler and Kraus 1977):

```
h = max(h_0, 2 m u*³ / B)
B = g α_T(T) Q_s / (ρ_w c_w)
u* = sqrt(ρ_a C_D / ρ_w) U
α_T(T) = (0.53 + 0.123 T − 0.0011 T²) × 10⁻⁴ 1/K
```

`Q_s` is the mean excess of the sunlight at the surface, `s_sfc Q (1 − α_p)`, over its yearly mean. The mean takes the months of the excess with less than half ice. The sunlight is the main part of the seasonal cycle of the net heat flux of the sea. `U` and `T`, in °C, are means over the same months. `U` is the mean speed of the surface wind with its eddies and its gusts, from the section "Water of the diagnostic climate". `α_T` is a fit to the table of the thermal expansion of sea water of salinity 35 in Gill (1982, appendix 3). It holds for −2 to 32 °C. Cold water has a small expansion, so a cold and windy sea mixes deep. `h_0` is the depth of the mixed layer of tier 1, which holds the winter mixing of the other seas.

| Constant | Value | Source |
| --- | --- | --- |
| `L_trace`, `u_fade`, `k_cur` (`current_trace_m`, `current_fade_m_s`, `current_keep`) | 1,500 km, 0.005 m/s, 0.6 | Tuned |
| Inner edge of the return of the upwelling heat | 10° | Klinger and Marotzke (2000) |
| `P_ot` (`overturning_w`) | 1.0 × 10¹⁵ W | Johns et al. (2011) give 1.33 × 10¹⁵ W at 26.5° N, with the range 0.9 × 10¹⁵ to 1.7 × 10¹⁵ W. Fitted |
| `L_ot` (`overturning_length_m`) | 2,500 km | Tuned |
| `φ_pole` (`polar_sea_deg`) | 70° | Tuned |
| Ramp of the overturning, band of a channel | 40 to 55°, 35 to 75° | Tuned |
| Range of the sea ice | 4 K below `T_f + 1 K` | Tuned |
| `F_last` | 5.3 W/m² | 4 kcal/(cm² yr), the heat from the sea at which the perennial ice of Maykut and Untersteiner (1971) vanishes |
| `m` | 0.4 | The share of the work of the wind that mixes the layer down (Niiler and Kraus 1977) |
| `C_D` | 1.2 × 10⁻³ | Large and Pond (1981), for 4 to 11 m/s |
| `ρ_w`, `c_w` | 1,025 kg/m³, 3,990 J/(kg K) | As in the section "Ocean currents" |

Sources: McCreary and Lu (1994), Klinger and Marotzke (2000), Johns et al. (2011), Ferreira et al. (2010), Wagner and Eisenman (2015), Thorndike (1992), Aagaard et al. (1981), Gordon (1981), Martinson (1990), Maykut and Untersteiner (1971), Kraus and Turner (1967), Niiler and Kraus (1977), Large and Pond (1981), Gill (1982).

### Water of the diagnostic climate

The water of each month is a steady budget of the column water `W`, in kg/m²:

```
E − P(W) − ∇·(u_w W) + ∇·(K ∇W) = 0
```

The unknown is the rain `P`. Newton steps solve it, with GMRES and a sparse factorization of the Jacobian as its preconditioner. The factorization of each month carries to the next round. If no cell is out of balance by more than 0.05 mm/day, the solve stops. It stops after 30 steps at most. In the first round, the water runs for two years, so that the soil and the snow carry from year to year.

The saturation column is `W_s = ρ H_q q_s(T_c) m(z)`, with `H_q` and `m(z)` of tier 1. `T_c` is the air temperature smoothed over the Rossby radius. The temperature of the free troposphere changes little within that radius (Charney 1963, and Sobel and Bretherton 2000). Over the sea, `T_c` leaves out the gap `ΔT_sea` of the section "Air masses", because the free troposphere is above the subcloud layer. `r = W / W_s` is the column relative humidity.

#### Transport

The wind of the water is:

```
u_w = (u − u_× + c (u_× − u_dry,×)) / s_w + v_e ŷ
c = 1 − exp(−min(D_E, z_i) / H)
D_E = π sqrt(2 K_E / |f|)
```

The wind along the isobars carries the whole column. The wind across the isobars fills the Ekman layer of the depth `D_E` (Holton and Hakim 2013, section 8.4.2). The layer ends at the trade inversion at `z_i`. It carries the share `c` of the water of a column with the humidity scale height `H`. The air that converges rises in deep convection and leaves at the top, dry. The inflow of a dry low, `u_dry,×`, returns within the mixed layer and carries no water.

The eddies mix the water with the diffusivity of the growth rate of Eady (1949):

```
K = K_min + σ_E L²
σ_E = 0.31 g |∂T_free/∂y| / (N T_free)
```

`T_free` is the zonal mean of the air temperature smoothed over the Rossby radius. The eddies grow on the gradient of the free troposphere, which is smooth within the Rossby radius (Charney 1963). The air of a baroclinic eddy moves along half the slope of the isentropes, `s = g ∂T_free/∂y / (N² T_free)` (Green 1970, and Vallis 2017, section 9.6). Air that moves poleward rises and brings the moister air from below. So the eddies also move the column poleward at `v_e = −K s / (2 H_q)`.

The eddies mix the humidity `W / m` of the layers that two columns share, through the mass `min(m_i, m_j)`. Each column holds the share `exp(−Δz / H)` of its water above the surface of the higher column.

Stable air below the dividing streamline cannot climb the step to a higher cell (Sheppard 1956, and Smith 1979). Only the air above `Δh − |u_n| / N` crosses, and that air holds the share `exp(−z / H)` of the column water. Above its lifting condensation level, saturated air rises with little stability (Durran and Klemp 1982). So the climb is `min(Δh, z_LCL)`, with `z_LCL = 125 m/K (T − T_d)` (Lawrence 2005). The dew point `T_d` comes from the humidity at the start of the solve.

#### Evaporation

The surface wind speed holds the eddies and the gusts. The mean of the squared speed is the square of the mean wind plus the variance of the winds about it. The eddies of the mixing length move at `K / L` in each horizontal direction (Peixoto and Oort 1992, section 11.2). The gusts of convection add `w_g` (Godfrey and Beljaars 1991):

```
U = sqrt((|u| / s_w)² + 2 (K / L)² + w_g²)
```

The subcloud layer over the sea takes the water of the surface. It entrains the drier air above it as fast as that air subsides (Betts and Ridgway 1989, and Lilly 1968):

```
E = ρ C_E U w_e (q_s(T_sea) − q_free) / (C_E U + w_e) (1 − f_ice) f_h
q_free = W / (ρ H_q m) exp(−h_sub / H_q)
```

`f_h` is the factor of the Humidity setting. The air subsides where its adiabatic warming meets its radiative cooling, `w_s = Q_r / (g / c_p − Γ)`. A layer heated from below grows into the stable air above it (Tennekes 1973, and Garratt 1992, section 6.1):

```
w_e = max(w_s, (1 + 2e) F / ((g / c_p − Γ) h_f))
F = C_E U ((T_sea − T)⁺ + 0.61 T q_s(T_sea) w_s / (C_E U + w_s))
```

`F` is the buoyancy flux of the surface, and its latent part takes the humidity of the steady layer. The humidity of the subcloud air is `(C_E U q_s(T_sea) + w_e q_free) / (C_E U + w_e)`.

Land evaporates by the formula of Penman and Monteith (Monteith 1965). The deficit of the air in it makes a wet surface evaporate at the rate of Priestley and Taylor (1972):

```
λ E_p = α Δ A_n / (Δ + γ_p (1 + r_s / r_a))
A_n = s_sfc S − l_net σ T⁴ − G − L_f M
r_a = 208 / u₂,  u₂ = 0.748 u₁₀
r_s = r_s0 / (1 − 0.0016 (298 K − T)²)
```

`α = 1.26`. `Δ` is the slope of the saturation vapor pressure, and `γ_p` is the psychrometric constant. `A_n` is the energy of the surface. It is the share `s_sfc` of the absorbed sunlight `S`, less three parts. The first part is the net longwave of the surface, as the share `l_net` of `σ T⁴`. The second part is the heat `G` that goes into the ground, and the third part is the energy that melts snow. `M` is the melt of the snow by the degree-day law, and `L_f = 3.34 × 10⁵ J/kg`. `r_a` is the aerodynamic resistance of the reference surface (Allen et al. 1998, Eqs. 4 and 47). The 2 m wind `u₂` comes from the 10 m wind `u₁₀` of land, and it is at least 0.5 m/s. The stomata close in the cold and in the heat (Jarvis 1976, and Noilhan and Planton 1989). Snow has no surface resistance for the share of the month that the degree-day law keeps snow on the ground. The heat of the ground is `G = c_G (T_m+1 − T_m−1)`, with the air temperatures of the months before and after (Allen et al. 1998, Eq. 43).

The water of the soil limits the evaporation, `E = E_p min(1, W_soil / (0.75 W_R))` (Manabe 1969), and land with snow evaporates at the potential rate. The dryness is `d = 1 − E / E_p`. The energy that dry ground does not evaporate warms it, until the longwave and the sensible heat carry it away:

```
ΔT_dry = λ (E_p − E) / (4 σ T³ + ρ c_p C_H |U|)
```

`ΔT_dry` adds to the sea-level temperature of land in the next round. The bare ground of the albedo and the dry lows take the yearly mean of `d`.

The soil is a bucket with the capacity `W_R` of the root zone. The root zone holds the largest deficit of the year (Gao et al. 2014, and Wang-Erlandsson et al. 2016). The deficit is the mass curve of the rain against the demand of the plants:

```
D(t) = max(0, D(t − 1) + (Ē E_p(t) / Ē_p − P(t)) Δt)
W_R = max(W_fc, max_t D(t))
```

`Ē` and `Ē_p` are the yearly means of `E` and `E_p`, and the curve runs over the second of two years. `W_fc` is the bucket of Manabe (1969). The snow of the section "Rain and snow" falls into a store, which melts at `c_M T⁺` for each day, with `T` in °C. The water above the capacity runs off. The air of land holds no more than its saturation, over ice below freezing (Alduchov and Eskridge 1996):

```
e_i = 611.21 Pa exp(22.587 (T − 273.16 K) / (T + 0.7 K))
```

#### Rain

The rain grows as an exponential of the column relative humidity (Bretherton et al. 2004). Above saturation, the excess rains out on the same time scale. The rain is the mean of that law over a Gaussian spread `σ` of the column relative humidity within the month. The mean has a closed form:

```
P = (W_s / τ) exp(−β_s p'⁺) E_σ[f(x)]
f(x) = exp(a (x − 1))   for x < 1
f(x) = 1 + a (x − 1)    for x ≥ 1
```

`p'` is the sea-level pressure above the zonal mean, in hPa. Air under a high subsides and rains less. The spread has an eddy part and a part from the deficit below a critical humidity:

```
σ² = (c_v r)² + min(m_σ², k (r_c − r)⁺)
c_v = L |∂T_free/∂y| (dq_s/dT) / q_s
k = min(k_sea + (1 − d)(k_land − k_sea), 1 / a)
```

The eddies move the air across the gradient of the saturation column by the mixing length `L`. So the column relative humidity spreads by `r L |∂ ln W_s/∂y|` (Peixoto and Oort 1992, section 11.2). Convection holds the column near the critical humidity `r_c` of the pickup of convective rain (Peters and Neelin 2006, and Neelin et al. 2009). So the deficit part is zero there. Over the sea, `k = k_sea`. Convection over sunlit wet land spreads the humidity more, so land rains at a lower mean column humidity than the sea (Schiro et al. 2016, and Bergemann and Jakob 2016). Dry ground gives no such spread, so over land `k` goes from `k_sea` to `k_land` with the wetness `1 − d`. The bound `k ≤ 1 / a` keeps the slope `d ln P / dr` at least `a / 2`, so the solve of each month converges. The mean of `f` over a Gaussian grows with the spread as `σ E[f'']`, so `∂P/∂σ = σ a² E[exp(a (x − 1)); x < 1]` in the Jacobian.

| Constant | Value | Source |
| --- | --- | --- |
| `H` (`humidity_depth_m`) | 2,500 m | ITU-R (2017) gives 2 km, and Otárola et al. (2010) give 1.8 ± 0.5 km. Fitted within 1,300 to 2,500 m |
| `K_E` (`ekman_viscosity`) | 5 m²/s | Holton and Hakim (2013), section 8.4.2: an Ekman depth of about 1 km at `f = 10⁻⁴ 1/s` |
| `z_i` (`inflow_top_m`) | 2,000 m | The base of the trade inversion is about 500 m in the east of the highs and about 2,000 m in the west and near the equator (American Meteorological Society, "Trade inversion") |
| `K_min` (`eddy_min`) | 2 × 10⁵ m²/s | Tuned. Armour et al. (2019) give 0.96 × 10⁶ m²/s, but their zonal-mean diffusivity holds the transport of the Hadley cells, which the wind of the model carries |
| `L` (`eddy_length_m`) | 500 km | Tuned |
| Factor of the Eady growth rate | 0.31 | Eady (1949) |
| `z_LCL` per kelvin of the dew-point depression | 125 m/K | Lawrence (2005) |
| `w_g` (`gust_m_s`) | 3 m/s | Tuned |
| `C_E`, `H_q`, `h_sub`, `Q_r`, `e` | 1.3 × 10⁻³, 2,400 m, 600 m, 2 K/day, 0.2 | The section "Constants of the water cycle" and the section "Air masses" |
| `α` | 1.26 | Priestley and Taylor (1972) |
| `s_sfc` (`surface_share`) | 0.665 | Trenberth et al. (2009) and Wild et al. (2013) give 0.64 to 0.69. Fitted |
| `l_net` (`net_longwave`) | 0.16 | Trenberth et al. (2009) and Wild et al. (2013) give 0.14 to 0.16. Fitted |
| `r_s0` (`surface_resistance`) | 85 s/m | Allen et al. (1998) give 70 s/m for the reference surface, and Allen et al. (2006) give 50 s/m by day and 200 s/m by night. Fitted within 50 to 200 s/m |
| `r_a`, `u₂ / u₁₀` | 208 / `u₂`, 0.748 | Allen et al. (1998), Eqs. 4 and 47 |
| Factor of the stomata | 0.0016 1/K², 298 K | Jarvis (1976), Noilhan and Planton (1989) |
| `c_G` (`ground_heat`) | 0.07 MJ/(m² day K) | Allen et al. (1998), Eq. 43 |
| `W_fc` (`soil_mm`), share of `W_R` for a wet soil | 150 mm, 0.75 | Manabe (1969) |
| `c_M` (`melt_mm_per_k_day`) | 4 mm/(K day) | Within the range 2.5 to 5.7 mm of Hock (2003) |
| `τ` (`rain_hours`) | 4.5 h | Betts and Miller (1986) give 1 to 5 h, and the monthly fit of Bretherton et al. (2004) gives about 6 h. Fitted within 2 to 7 h |
| `a` (`rain_steepness`) | 13.3 | Bretherton et al. (2004) give 15.6 for daily means and 11.4 for monthly means. Fitted within that range |
| `β_s` (`subsidence_per_hpa`) | 0.1 1/hPa | Tuned |
| `k_sea` (`deficit_spread`) | 0.04 | The fit to the monthly rain of ERA5 against the monthly column relative humidity, within 60° of the equator, over the sea |
| `k_land` (`deficit_spread_land`) | 0.06 | The same fit over land gives 0.06 to 0.075, and the bound `1 / a` closes the range. Fitted |
| `m_σ` (`spread_max`) | 0.18 | The plateau of the spread of the same fit, 0.15 to 0.21 |
| `r_c` (`spread_top`) | 0.8 | Neelin et al. (2009) give 0.75 to 0.8 |
| Newton steps, GMRES vectors, tolerance (`water_newton`, `water_corrections`, `water_tolerance`) | 30, 12, 0.05 mm/day | Numerical choice |
| Dryness at the start | 0.5 | Numerical choice |

Sources: Bretherton et al. (2004), Betts and Miller (1986), Peters and Neelin (2006), Neelin et al. (2009), Schiro et al. (2016), Bergemann and Jakob (2016), Charney (1963), Sobel and Bretherton (2000), Holton and Hakim (2013), American Meteorological Society, Eady (1949), Green (1970), Vallis (2017), Armour et al. (2019), Sheppard (1956), Smith (1979), Durran and Klemp (1982), Lawrence (2005), Peixoto and Oort (1992), Godfrey and Beljaars (1991), Betts and Ridgway (1989), Lilly (1968), Tennekes (1973), Garratt (1992), Monteith (1965), Priestley and Taylor (1972), Allen et al. (1998), Allen et al. (2006), Jarvis (1976), Noilhan and Planton (1989), Trenberth et al. (2009), Wild et al. (2013), Manabe (1969), Gao et al. (2014), Wang-Erlandsson et al. (2016), Hock (2003), Alduchov and Eskridge (1996), ITU-R (2017), Otárola et al. (2010).

### Clouds of the diagnostic climate

The rain moves the clouds, and the clouds keep their global mean `c_0` of the section "Clouds". The rain of a cloudy sky scales with the water that condenses in it. That water follows the saturation humidity of the air (Betts and Harshvardhan 1987). So cold air is cloudy with little rain:

```
c_r = 1 − exp(−P_month q_s(288.15 K) / (P_c q_s(T)))
c = clamp(c_0 + s_c (c_r − c̄_r), 0.05, 0.95)
```

`P_month` is the rain of the month, in mm. `c̄_r` is the global mean of `c_r`, by area.

| Constant | Value | Source |
| --- | --- | --- |
| `P_c` (`cloud_rain_mm`) | 100 mm | Tuned |
| `s_c` (`cloud_spread`) | 0.6 | Tuned |
| Bounds of `c` | 0.05, 0.95 | Numerical choice |

Source: Betts and Harshvardhan (1987).

### Shared steps of the diagnostic climate

The diagnostic climate shares these steps with a run:

- The insolation of the section "Insolation", and the gray balance of the section "Gray atmosphere", which gives `T_0` and the line of the outgoing infrared.
- The gyres of the section "Ocean currents".
- The snow share of the section "Rain and snow".
- The section "Finishing step" brings the monthly means of the diagnostic climate to the finishing grid.
- The classes of the section "Köppen-Geiger classes" and the checks of the Earth preset.

| Constant | Value | Source |
| --- | --- | --- |
| Rounds, share of the change of a round (`rounds`, `round_relax`) | 5, 0.5 | Numerical choice |
| Parts of a month for the insolation | 6 | Numerical choice |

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

The Air card shows the greenhouse warming: the mean surface temperature `T_s` under the atmosphere less the temperature `T_e` of the same planet with no air. Both use the mean flux over the orbit and the planetary albedo of the Earth, `α = 0.30`.

```
F = L (1 − α) / (16 π a² sqrt(1 − e²))
T_e = (F / σ)^(1/4)
OLR(T_s, c_0) = F
```

`OLR` is the outgoing infrared of the section "Clouds", with the specific humidity at `T_s` and the cloud cover `c_0` of tier 1. A planet with no air has no vapor and no clouds, so its `T_s` is `T_e`. `T_s` is the lowest root above `T_e`. If no root is below 700 K, the water vapor feedback runs away, and the card shows no value. The Earth gets `T_e = 255 K` and a warming of 34.6 K. Pierrehumbert (2010), Section 3.1, gives 255 K and 33 K. The card takes one temperature and the cloud cover `c_0` for the whole planet, and at 288 K this gives an OLR of 235.8 W/m², 3.9 W/m² below the 239.7 W/m² of a black body at 255 K. The card needs 1.6 K more to give the OLR of 255 K.

Sources: Pierrehumbert (2010).

## Observations for the checks

The checks of the Earth preset compare its outputs with these data sets. `docs/isotherm/DESIGN.md` lists the checks under "Correctness". Each data set other than the published values gives the means of 1991 to 2020.

| Data set | License | Outputs |
| --- | --- | --- |
| Köppen-Geiger maps of Beck et al. (2023), and the monthly temperature and precipitation that the maps come from | CC BY 4.0 | Climate classes, and the surface air temperature and the precipitation over land |
| ERA5 monthly averaged data on single levels (Copernicus Climate Change Service, 2019), described in Hersbach et al. (2020), from the copy of NSF NCAR (European Centre for Medium-Range Weather Forecasts, 2019) | CC BY 4.0 | Surface air temperature over the sea, sea ice, sea-level pressure, 10 m wind, total cloud cover, sea surface temperature, 2 m dew point, snowfall, soil water, runoff |
| GPCP monthly precipitation, version 2.3 (Adler et al., 2017), described in Adler et al. (2018) | CC0 | Precipitation over the sea |
| Hourly drifter data of the NOAA Global Drifter Program, version 2.01 (Elipot et al., 2022), described in Elipot et al. (2016) | Public domain | Ocean currents |
| ETOPO 2022 at 60 arc seconds (NOAA National Centers for Environmental Information, 2022) | Public domain | The mean height of the land points of the 1° climatology of Beck et al. |
| Zonal mean sea-level temperature of the northern hemisphere, North, Cahalan, and Coakley (1981), Table 1 | Published values | The pole-to-equator difference of tier 1 |
| Global means at the top of the atmosphere of CERES EBAF Ed4.1 for July 2005 to June 2015, NASA (2021), Tables 2-1 and 4-1 | Published values | The clear-sky outgoing infrared, the clear-sky reflected light, and the cloud effects |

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

The regional checks use these boxes. A land box counts only land cells, and a sea box counts only sea cells:

| Region | Kind | Latitude | Longitude | Check |
| --- | --- | --- | --- | --- |
| Deccan plateau | Land | 8° N to 24° N | 72° E to 84° E | The rain of June to September, and its share of the yearly rain |
| US Great Plains | Land | 30° N to 49° N | 105° W to 95° W | The yearly rain, and the yearly rain of the east half, 100° W to 95° W, minus that of the west half |
| Patagonia, east of the Andes | Land | 50° S to 35° S | 70° W to 62° W | The yearly rain |
| Western Argentina | Land | 35° S to 22° S | 70° W to 62° W | The yearly rain |
| Northeast Brazil | Land | 15° S to 2° S | 45° W to 35° W | The yearly rain, and the month of its peak |
| North Atlantic | Sea | 40° N to 65° N | 60° W to 5° W | The yearly sea surface temperature |

The error of a rain is `|P_model − P_obs| / P_obs`. The check of the difference of the Great Plains is 1 if the model has the sign of the observations, and 0 otherwise. The report gives both differences. The rain of the model counts only the cells and months that have an observation. The month of a peak is the phase of the first harmonic of the twelve monthly means, and its error is the shortest distance on the circle of the year. The checks of the subtropical high and of the edge of the trade winds in January and July use the monthly zonal means, as the yearly checks do.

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

`scripts/isotherm-data/points.py` writes the yearly mean temperature and the yearly mean precipitation of each land point of the 1° climatology of Beck et al., without Antarctica, to the file `earth-points.txt` of `isotherm-sim`. The height of a point is the mean of ETOPO 2022 over the land texels of the point. The checks of the land points compare each point with the fine temperature of the model at that height and with the B-spline of the precipitation over the land cells. They use the finished values if the run has them, and they weight each point by its area. The check of the rain shadow divides the mean precipitation of the land points at 40 to 50° S from 71 to 66° W by that from 76 to 72.5° W.

North, Cahalan, and Coakley fit the yearly mean as `T(x) = T_0 + T_2 P_2(x)`, with `x` the sine of the latitude, `T_0 = 14.9 °C`, and `T_2 = −28.0 °C`. The equator is then `1.5 |T_2| = 42 °C` warmer than the pole. A test fits the same curve to the model after 12 years on a grid of 32 cells on each face, and it requires a difference within 5 °C of 42 °C.

Over land, the checks of temperature and precipitation use the climatology of Beck et al., not ERA5 or GPCP. The maps come from that climatology, so a model that passes those checks gets the inputs of the Köppen classes right. Beck et al. make the climatology from WorldClim V2, CHELSA V1.2, CHELSA V2.1, and CHPclim V1, moved to 1991 to 2020 with CRU TS V4.07 for temperature and GPCC V2022 for precipitation. They give it at 0.01°, 0.1°, 0.5°, and 1°. The coarse maps come from the 0.01° map by majority resampling, and the coarse climatologies come from the 0.01° climatology by averaging.

## References

Aagaard, K., Coachman, L. K., & Carmack, E. (1981). On the halocline of the Arctic Ocean. Deep Sea Research Part A, 28(6), 529–545.

Abramowitz, M., & Stegun, I. A. (1964). Handbook of Mathematical Functions with Formulas, Graphs, and Mathematical Tables. National Bureau of Standards.

Adler, R. F., Sapiano, M. R. P., Huffman, G. J., Wang, J.-J., Gu, G., Bolvin, D., Chiu, L., Schneider, U., Becker, A., Nelkin, E., Xie, P., Ferraro, R., & Shin, D.-B. (2018). The Global Precipitation Climatology Project (GPCP) monthly analysis (new version 2.3) and a review of 2017 global precipitation. Atmosphere, 9(4), 138. https://doi.org/10.3390/atmos9040138

Adler, R., Wang, J.-J., Sapiano, M., Huffman, G., Chiu, L., Xie, P.-P., Ferraro, R., Schneider, U., Becker, A., Bolvin, D., Nelkin, E., Gu, G., & NOAA CDR Program. (2017). Global Precipitation Climatology Project (GPCP) Climate Data Record (CDR), Version 2.3 (Monthly). NOAA National Centers for Environmental Information. https://doi.org/10.7289/V56971M6

Alduchov, O. A., & Eskridge, R. E. (1996). Improved Magnus form approximation of saturation vapor pressure. Journal of Applied Meteorology, 35(4), 601–609.

Allen, R. G., Pereira, L. S., Raes, D., & Smith, M. (1998). Crop evapotranspiration: Guidelines for computing crop water requirements (FAO Irrigation and Drainage Paper 56). Food and Agriculture Organization of the United Nations. https://www.fao.org/3/X0490E/x0490e00.htm

Allen, R. G., et al. (2006). A recommendation on standardized surface resistance for hourly calculation of reference ETo by the FAO56 Penman-Monteith method. Agricultural Water Management, 81(1–2), 1–22.

American Meteorological Society. Trade inversion. In Glossary of Meteorology. American Meteorological Society.

Amestoy, P. R., Davis, T. A., & Duff, I. S. (1996). An approximate minimum degree ordering algorithm. SIAM Journal on Matrix Analysis and Applications, 17(4), 886–905. https://doi.org/10.1137/S0895479894278952

Arakawa, A., & Lamb, V. R. (1977). Computational design of the basic dynamical processes of the UCLA general circulation model. Methods in Computational Physics, 17, 173–265. https://doi.org/10.1016/B978-0-12-460817-7.50009-4

Arakawa, A., & Schubert, W. H. (1974). Interaction of a cumulus cloud ensemble with the large-scale environment, Part I. Journal of the Atmospheric Sciences, 31(3), 674–701.

Armour, K. C., Siler, N., Donohoe, A., & Roe, G. H. (2019). Meridional atmospheric heat transport constrained by energetics and mediated by large-scale diffusion. Journal of Climate, 32(12), 3655–3680. https://doi.org/10.1175/JCLI-D-18-0563.1. The model uses the revised manuscript of January 2019: https://eartharxiv.org/repository/object/1237/download/2843/

Barry, R. G. (2008). Mountain Weather and Climate (3rd ed.). Cambridge University Press.

Barth, T. J., & Jespersen, D. C. (1989). The design and application of upwind schemes on unstructured meshes. AIAA Paper 89-0366. https://doi.org/10.2514/6.1989-366

Beck, H. E., McVicar, T. R., Vergopolan, N., Berg, A., Lutsko, N. J., Dufour, A., Zeng, Z., Jiang, X., van Dijk, A. I. J. M., & Miralles, D. G. (2023). High-resolution (1 km) Köppen-Geiger maps for 1901–2099 based on constrained CMIP6 projections. Scientific Data, 10, 724. https://doi.org/10.1038/s41597-023-02549-6

Beljaars, A. C. M., Brown, A. R., & Wood, N. (2004). A new parametrization of turbulent orographic form drag. Quarterly Journal of the Royal Meteorological Society, 130(599), 1327–1347. https://doi.org/10.1256/qj.03.73

Bellouin, N., Boucher, O., Haywood, J., & Reddy, M. S. (2005). Global estimate of aerosol direct radiative forcing from satellite measurements. Nature, 438(7071), 1138–1141. https://doi.org/10.1038/nature04348

Bergemann, M., & Jakob, C. (2016). How important is tropospheric humidity for coastal rainfall in the tropics? Geophysical Research Letters, 43.

Berger, A. L. (1978). Long-term variations of daily insolation and Quaternary climatic changes. Journal of the Atmospheric Sciences, 35(12), 2362–2367. https://doi.org/10.1175/1520-0469(1978)035<2362:ltvodi>2.0.co;2

Betts, A. K., & Harshvardhan. (1987). Thermodynamic constraint on the cloud liquid water feedback in climate models. Journal of Geophysical Research: Atmospheres, 92(D7), 8483–8485.

Betts, A. K., & Miller, M. J. (1986). A new convective adjustment scheme. Part II: Single column tests using GATE wave, BOMEX, ATEX and arctic air-mass data sets. Quarterly Journal of the Royal Meteorological Society, 112(473), 693–709.

Betts, A. K., & Ridgway, W. (1989). Climatic equilibrium of the atmospheric convective boundary layer over a tropical ocean. Journal of the Atmospheric Sciences, 46(17), 2621–2641.

Bolton, D. (1980). The computation of equivalent potential temperature. Monthly Weather Review, 108(7), 1046–1053. https://doi.org/10.1175/1520-0493(1980)108<1046:tcoept>2.0.co;2

Braithwaite, R. J. (1995). Positive degree-day factors for ablation on the Greenland ice sheet studied by energy-balance modelling. Journal of Glaciology, 41(137), 153–160. https://doi.org/10.3189/S0022143000017846

Bretherton, C. S., Peters, M. E., & Back, L. E. (2004). Relationships between water vapor path and precipitation over the tropical oceans. Journal of Climate, 17(7), 1517–1528.

Bretherton, C. S., & Smolarkiewicz, P. K. (1989). Gravity waves, compensating subsidence and detrainment around cumulus clouds. Journal of the Atmospheric Sciences, 46(6), 740–759.

Briegleb, B. P., Bitz, C. M., Hunke, E. C., Lipscomb, W. H., Holland, M. M., Schramm, J. L., & Moritz, R. E. (2004). Scientific description of the sea ice component in the Community Climate System Model, Version 3 (NCAR Technical Note NCAR/TN-463+STR). National Center for Atmospheric Research. https://doi.org/10.5065/D6HH6H1P

Briegleb, B. P., Minnis, P., Ramanathan, V., & Harrison, E. (1986). Comparison of regional clear-sky albedos inferred from satellite observations and model computations. Journal of Climate and Applied Meteorology, 25(2), 214–226.

Briggs, W. L., Henson, V. E., & McCormick, S. F. (2000). A Multigrid Tutorial (2nd ed.). SIAM. https://doi.org/10.1137/1.9780898719505

Brunette, C., Tremblay, L. B., & Newton, R. (2022). A new state-dependent parameterization for the free drift of sea ice. The Cryosphere, 16(2), 533–557. https://doi.org/10.5194/tc-16-533-2022

Budyko, M. I. (1969). The effect of solar radiation variations on the climate of the Earth. Tellus, 21(5), 611–619. https://doi.org/10.1111/j.2153-3490.1969.tb00466.x

Calov, R., & Greve, R. (2005). A semi-analytical solution for the positive degree-day model with stochastic temperature variations. Journal of Glaciology, 51(172), 173–175. https://doi.org/10.3189/172756505781829601

Charney, J. G. (1963). A note on large-scale motions in the tropics. Journal of the Atmospheric Sciences, 20(6), 607–609.

Copernicus Climate Change Service. (2019). ERA5 monthly averaged data on single levels from 1940 to present. Copernicus Climate Change Service (C3S) Climate Data Store (CDS). https://doi.org/10.24381/cds.f17050d7

Codron, F. (2012). Ekman heat transport for slab oceans. Climate Dynamics, 38(1–2), 379–389. https://doi.org/10.1007/s00382-011-1031-3

Cormier, J. G., Hodges, J. T., & Drummond, J. R. (2005). Infrared water vapor continuum absorption at atmospheric temperatures. The Journal of Chemical Physics, 122(11). https://doi.org/10.1063/1.1862623

Culf, A. D., Fisch, G., & Hodnett, M. G. (1995). The albedo of Amazonian forest and ranch land. Journal of Climate, 8(6), 1544–1554.

Davis, T. A. (2006). Direct Methods for Sparse Linear Systems. SIAM. https://doi.org/10.1137/1.9780898718881

DeCosmo, J., Katsaros, K. B., Smith, S. D., Anderson, R. J., Oost, W. A., Bumke, K., & Chadwick, H. (1996). Air-sea exchange of water vapor and sensible heat: The Humidity Exchange Over the Sea (HEXOS) results. Journal of Geophysical Research: Oceans, 101(C5), 12001–12016. https://doi.org/10.1029/95JC03796

Dickinson, R. E., Henderson-Sellers, A., & Kennedy, P. J. (1993). Biosphere-Atmosphere Transfer Scheme (BATS) Version 1e as coupled to the NCAR Community Climate Model (NCAR Technical Note NCAR/TN-387+STR). https://doi.org/10.5065/D67W6959

Donohoe, A., & Battisti, D. S. (2011). Atmospheric and surface contributions to planetary albedo. Journal of Climate, 24(16), 4402–4418. https://doi.org/10.1175/2011JCLI3946.1. The model uses the revised manuscript of 12 November 2010: https://atmos.uw.edu/~david/Donohoe_Battisti_Albedo.pdf

Durran, D. R., & Klemp, J. B. (1982). On the effects of moisture on the Brunt-Väisälä frequency. Journal of the Atmospheric Sciences, 39(10), 2152–2158.

Eady, E. T. (1949). Long waves and cyclone waves. Tellus, 1(3), 33–52.

ECMWF. (2016). IFS Documentation CY41R2 – Part IV: Physical processes. European Centre for Medium-Range Weather Forecasts.

ECMWF. (2021). IFS Documentation CY47R3 – Part IV: Physical processes. European Centre for Medium-Range Weather Forecasts. https://doi.org/10.21957/eyrpir4vj

Ekman, V. W. (1905). On the influence of the earth's rotation on ocean-currents. Arkiv för Matematik, Astronomi och Fysik, 2(11), 1–52.

Emanuel, K. A., Neelin, J. D., & Bretherton, C. S. (1994). On large-scale circulations in convecting atmospheres. Quarterly Journal of the Royal Meteorological Society, 120(519), 1111–1143. https://doi.org/10.1002/qj.49712051902

Essery, R. (2006). Snow modelling. In ECMWF Seminar on Polar Meteorology, 4–8 September 2006 (pp. 129–142). European Centre for Medium-Range Weather Forecasts.

Elipot, S., Lumpkin, R., Perez, R. C., Lilly, J. M., Early, J. J., & Sykulski, A. M. (2016). A global surface drifter data set at hourly resolution. Journal of Geophysical Research: Oceans, 121(5), 2937–2966. https://doi.org/10.1002/2016JC011716

Elipot, S., Sykulski, A., Lumpkin, R., Centurioni, L., & Pazos, M. (2022). Hourly location, current velocity, and temperature collected from Global Drifter Program drifters world-wide, version 2.01. NOAA National Centers for Environmental Information. https://doi.org/10.25921/x46c-3620

European Centre for Medium-Range Weather Forecasts. (2019). ERA5 Reanalysis (Monthly Mean 0.25 Degree Latitude-Longitude Grid). NSF National Center for Atmospheric Research. https://doi.org/10.5065/P8GT-0R61

Ferreira, D., Marshall, J., & Campin, J.-M. (2010). Localization of deep water formation: Role of atmospheric moisture transport and geometrical constraints on ocean circulation. Journal of Climate, 23(6), 1456–1476.

Ferziger, J. H., & Perić, M. (2002). Computational Methods for Fluid Dynamics (3rd ed.). Springer.

Flato, G. M., & Hibler, W. D. (1992). Modeling pack ice as a cavitating fluid. Journal of Physical Oceanography, 22(6), 626–651. https://doi.org/10.1175/1520-0485(1992)022<0626:MPIAAC>2.0.CO;2

Forgan, D. (2014). Assessing circumbinary habitable zones using latitudinal energy balance modelling. Monthly Notices of the Royal Astronomical Society, 437(2), 1352–1361. https://doi.org/10.1093/mnras/stt1964

Frierson, D. M. W., Held, I. M., & Zurita-Gotor, P. (2006). A gray-radiation aquaplanet moist GCM. Part I: Static stability and eddy scale. Journal of the Atmospheric Sciences, 63(10), 2548–2566. https://doi.org/10.1175/jas3753.1

Frierson, D. M. W., Held, I. M., & Zurita-Gotor, P. (2007). A gray-radiation aquaplanet moist GCM. Part II: Energy transports in altered climates. Journal of the Atmospheric Sciences, 64(5), 1680–1693. https://doi.org/10.1175/jas3913.1

Frierson, D. M. W., Lu, J., & Chen, G. (2007). Width of the Hadley cell in simple and comprehensive general circulation models. Geophysical Research Letters, 34(18), L18804. https://doi.org/10.1029/2007gl031115

Gao, H., Hrachowitz, M., Schymanski, S. J., Fenicia, F., Sriwongsitanon, N., & Savenije, H. H. G. (2014). Climate controls how ecosystems size the root zone storage capacity at catchment scale. Geophysical Research Letters, 41(22), 7916–7923.

Garratt, J. R. (1992). The atmospheric boundary layer. Cambridge University Press.

Gent, P. R., & McWilliams, J. C. (1990). Isopycnal mixing in ocean circulation models. Journal of Physical Oceanography, 20(1), 150–155. https://doi.org/10.1175/1520-0485(1990)020<0150:IMIOCM>2.0.CO;2

George, A. (1973). Nested dissection of a regular finite element mesh. SIAM Journal on Numerical Analysis, 10(2), 345–363. https://doi.org/10.1137/0710032

Gill, A. E. (1968). A linear model of the Antarctic Circumpolar Current. Journal of Fluid Mechanics, 32(3), 465–488. https://doi.org/10.1017/S0022112068000868

Gill, A. E. (1980). Some simple solutions for heat-induced tropical circulation. Quarterly Journal of the Royal Meteorological Society, 106(449), 447–462. https://doi.org/10.1002/qj.49710644905

Gill, A. E. (1982). Atmosphere-Ocean Dynamics. Academic Press.

Godfrey, J. S. (1989). A Sverdrup model of the depth-integrated flow for the world ocean allowing for island circulations. Geophysical and Astrophysical Fluid Dynamics, 45(1–2), 89–112. https://doi.org/10.1080/03091928908208894

Godfrey, J. S., & Beljaars, A. C. M. (1991). On the turbulent fluxes of buoyancy, heat and moisture at the air-sea interface at low wind speeds. Journal of Geophysical Research: Oceans, 96(C12), 22043–22048.

Golub, G. H., & Van Loan, C. F. (2013). Matrix Computations (4th ed.). Johns Hopkins University Press.

Gordon, A. L. (1981). Seasonality of Southern Ocean sea ice. Journal of Geophysical Research, 86(C5), 4193–4197.

Graham, N. E., & Barnett, T. P. (1987). Sea surface temperature, surface wind divergence, and convection over tropical oceans. Science, 238(4827), 657–659.

Green, J. S. A. (1970). Transfer properties of the large-scale eddies and the general circulation of the atmosphere. Quarterly Journal of the Royal Meteorological Society, 96(408), 157–185. https://doi.org/10.1002/qj.49709640802

Hansen, J. E., & Travis, L. D. (1974). Light scattering in planetary atmospheres. Space Science Reviews, 16(4), 527–610. https://doi.org/10.1007/BF00168069

Hartmann, D. L. (2016). Global Physical Climatology (2nd ed.). Elsevier.

Held, I. M. (1975). Momentum transport by quasi-geostrophic eddies. Journal of the Atmospheric Sciences, 32(7), 1494–1497. https://doi.org/10.1175/1520-0469(1975)032<1494:MTBQGE>2.0.CO;2

Held, I. M. (2000). The general circulation of the atmosphere. In Proceedings of the 2000 Program in Geophysical Fluid Dynamics. Woods Hole Oceanographic Institution.

Held, I. M., & Hou, A. Y. (1980). Nonlinear axially symmetric circulations in a nearly inviscid atmosphere. Journal of the Atmospheric Sciences, 37(3), 515–533. https://doi.org/10.1175/1520-0469(1980)037<0515:nascia>2.0.co;2

Held, I. M., & Larichev, V. D. (1996). A scaling theory for horizontally homogeneous, baroclinically unstable flow on a beta plane. Journal of the Atmospheric Sciences, 53(7), 946–952. https://doi.org/10.1175/1520-0469(1996)053<0946:ASTFHH>2.0.CO;2

Held, I. M., & Suarez, M. J. (1994). A proposal for the intercomparison of the dynamical cores of atmospheric general circulation models. Bulletin of the American Meteorological Society, 75(10), 1825–1830. https://doi.org/10.1175/1520-0477(1994)075<1825:APFTIO>2.0.CO;2

Hersbach, H., Bell, B., Berrisford, P., Hirahara, S., Horányi, A., Muñoz-Sabater, J., Nicolas, J., Peubey, C., Radu, R., Schepers, D., Simmons, A., Soci, C., Abdalla, S., Abellan, X., Balsamo, G., Bechtold, P., Biavati, G., Bidlot, J., Bonavita, M., … Thépaut, J.-N. (2020). The ERA5 global reanalysis. Quarterly Journal of the Royal Meteorological Society, 146(730), 1999–2049. https://doi.org/10.1002/qj.3803

Hibler, W. D., & Ackley, S. F. (1982). On modeling the Weddell Sea pack ice. Annals of Glaciology, 3, 125–130. https://doi.org/10.3189/S0260305500002640

Hock, R. (2003). Temperature index melt modelling in mountain areas. Journal of Hydrology, 282(1–4), 104–115. https://doi.org/10.1016/S0022-1694(03)00257-9

Holton, J. R., & Hakim, G. J. (2013). An Introduction to Dynamic Meteorology (5th ed.). Academic Press.

Hoskins, B. J., & Valdes, P. J. (1990). On the existence of storm-tracks. Journal of the Atmospheric Sciences, 47(15), 1854–1864.

Hunke, E. C., & Lipscomb, W. H. (2010). CICE: the Los Alamos sea ice model documentation and software user's manual, version 4.1 (LA-CC-06-012). Los Alamos National Laboratory.

Hwang, Y.-T., & Frierson, D. M. W. (2010). Increasing atmospheric poleward energy transport with global warming. Geophysical Research Letters, 37(24), L24807. https://doi.org/10.1029/2010gl045440

ITU-R. (2017). Recommendation ITU-R P.835-6: Reference standard atmospheres. International Telecommunication Union.

Jarvis, P. G. (1976). The interpretation of the variations in leaf water potential and stomatal conductance found in canopies in the field. Philosophical Transactions of the Royal Society B, 273(927), 593–610.

Jasak, H. (1996). Error analysis and estimation for the finite volume method with applications to fluid flows (PhD thesis). Imperial College London.

Jennings, K. S., Winchell, T. S., Livneh, B., & Molotch, N. P. (2018). Spatial variation of the rain–snow temperature threshold across the Northern Hemisphere. Nature Communications, 9, 1148. https://doi.org/10.1038/s41467-018-03629-7

Johns, W. E., Baringer, M. O., Beal, L. M., Cunningham, S. A., Kanzow, T., Bryden, H. L., Hirschi, J. J. M., Marotzke, J., Meinen, C. S., Shaw, B., & Curry, R. (2011). Continuous, array-based estimates of Atlantic Ocean heat transport at 26.5°N. Journal of Climate, 24(10), 2429–2449. https://doi.org/10.1175/2010JCLI3997.1

Jolly, W. M., Nemani, R., & Running, S. W. (2005). A generalized, bioclimatic index to predict foliar phenology in response to climate. Global Change Biology, 11(4), 619–632. https://doi.org/10.1111/j.1365-2486.2005.00930.x

Joshi, M. M., & Haberle, R. M. (2012). Suppression of the water ice and snow albedo feedback on planets orbiting red dwarf stars and the subsequent widening of the habitable zone. Astrobiology, 12(1), 3–8. https://doi.org/10.1089/ast.2011.0668

Karger, D. N., Conrad, O., Böhner, J., Kawohl, T., Kreft, H., Soria-Auza, R. W., Zimmermann, N. E., Linder, H. P., & Kessler, M. (2017). Climatologies at high resolution for the earth's land surface areas. Scientific Data, 4, 170122. https://doi.org/10.1038/sdata.2017.122

Kattel, D. B., Yao, T., Yang, K., Tian, L., Yang, G., & Joswiak, D. (2013). Temperature lapse rate in complex mountain terrain on the southern slope of the central Himalayas. Theoretical and Applied Climatology, 113(3–4), 671–682.

Kelliher, F. M., Leuning, R., Raupach, M. R., & Schulze, E.-D. (1995). Maximum conductances for evaporation from global vegetation types. Agricultural and Forest Meteorology, 73(1–2), 1–16. https://doi.org/10.1016/0168-1923(94)02178-M

Kiehl, J. T., & Trenberth, K. E. (1997). Earth's annual global mean energy budget. Bulletin of the American Meteorological Society, 78(2), 197–208. https://doi.org/10.1175/1520-0477(1997)078<0197:EAGMEB>2.0.CO;2

Klinger, B. A., & Marotzke, J. (2000). Meridional heat transport by the subtropical cell. Journal of Physical Oceanography, 30(4), 696–705.

Kopparapu, R. K., Ramirez, R., Kasting, J. F., Eymet, V., Robinson, T. D., Mahadevan, S., Terrien, R. C., Domagal-Goldman, S., Meadows, V., & Deshpande, R. (2013). Habitable zones around main-sequence stars: New estimates. The Astrophysical Journal, 765(2), 131. https://doi.org/10.1088/0004-637x/765/2/131

Kopparapu, R. K., Ramirez, R. M., SchottelKotte, J., Kasting, J. F., Domagal-Goldman, S., & Eymet, V. (2014). Habitable zones around main-sequence stars: Dependence on planetary mass. The Astrophysical Journal Letters, 787(2), L29. https://doi.org/10.1088/2041-8205/787/2/l29

Kraus, E. B., & Turner, J. S. (1967). A one-dimensional model of the seasonal thermocline II. The general theory and its consequences. Tellus, 19(1), 98–106.

Kuipers Munneke, P., et al. (2008). Analysis of clear-sky Antarctic snow albedo using observations and radiative transfer modeling. Journal of Geophysical Research: Atmospheres, 113, D17118.

Lacis, A. A., & Hansen, J. E. (1974). A parameterization for the absorption of solar radiation in the Earth's atmosphere. Journal of the Atmospheric Sciences, 31(1), 118–133.

Large, W. G., & Pond, S. (1981). Open ocean momentum flux measurements in moderate to strong winds. Journal of Physical Oceanography, 11(3), 324–336. https://doi.org/10.1175/1520-0485(1981)011<0324:OOMFMI>2.0.CO;2

Lawrence, M. G. (2005). The relationship between relative humidity and the dewpoint temperature in moist air: A simple conversion and applications. Bulletin of the American Meteorological Society, 86(2), 225–233. https://doi.org/10.1175/BAMS-86-2-225

Lilly, D. K. (1968). Models of cloud-topped mixed layers under a strong inversion. Quarterly Journal of the Royal Meteorological Society, 94(401), 292–309.

Lindzen, R. S., & Hou, A. Y. (1988). Hadley circulations for zonally averaged heating centered off the equator. Journal of the Atmospheric Sciences, 45(17), 2416–2427. https://doi.org/10.1175/1520-0469(1988)045<2416:hcfzah>2.0.co;2

Lindzen, R. S., & Nigam, S. (1987). On the role of sea surface temperature gradients in forcing low-level winds and convergence in the tropics. Journal of the Atmospheric Sciences, 44(17), 2418–2436. https://doi.org/10.1175/1520-0469(1987)044<2418:otross>2.0.co;2

Liou, K. N. (2002). An Introduction to Atmospheric Radiation (2nd ed.). Academic Press.

Loeb, N. G., Doelling, D. R., Wang, H., Su, W., Nguyen, C., Corbett, J. G., Liang, L., Mitrescu, C., Rose, F. G., & Kato, S. (2018). Clouds and the Earth's Radiant Energy System (CERES) Energy Balanced and Filled (EBAF) top-of-atmosphere (TOA) Edition-4.0 data product. Journal of Climate, 31(2), 895–918. https://doi.org/10.1175/JCLI-D-17-0208.1

Lu, J., Zhou, W., Kong, H., Leung, L. R., Harrop, B., & Song, F. (2022). On the diffusivity of moist static energy and implications for the polar amplification response to climate warming. Journal of Climate, 35(21), 3527–3546. https://doi.org/10.1175/JCLI-D-21-0721.1

Manabe, S. (1969). Climate and the ocean circulation: I. The atmospheric circulation and the hydrology of the earth's surface. Monthly Weather Review, 97(11), 739–774. https://doi.org/10.1175/1520-0493(1969)097<0739:catoc>2.3.co;2

Manabe, S., & Strickler, R. F. (1964). Thermal equilibrium of the atmosphere with a convective adjustment. Journal of the Atmospheric Sciences, 21(4), 361–385.

Marshall, J., Donohoe, A., Ferreira, D., & McGee, D. (2014). The ocean's role in setting the mean position of the Inter-Tropical Convergence Zone. Climate Dynamics, 42(7–8), 1967–1979. https://doi.org/10.1007/s00382-013-1767-z

Martinson, D. G. (1990). Evolution of the Southern Ocean winter mixed layer and sea ice: Open ocean deepwater formation and ventilation. Journal of Geophysical Research, 95(C7), 11641–11654.

Matsuno, T. (1966). Quasi-geostrophic motions in the equatorial area. Journal of the Meteorological Society of Japan, 44(1), 25–43. https://doi.org/10.2151/jmsj1965.44.1_25

Maykut, G. A., & Untersteiner, N. (1971). Some results from a time-dependent thermodynamic model of sea ice. Journal of Geophysical Research, 76(6), 1550–1575. https://doi.org/10.1029/JC076i006p01550

McCreary, J. P., & Lu, P. (1994). Interaction between the subtropical and equatorial ocean circulations: The subtropical cell. Journal of Physical Oceanography, 24(2), 466–497.

Meador, W. E., & Weaver, W. R. (1980). Two-stream approximations to radiative transfer in planetary atmospheres: A unified description of existing methods and a new improvement. Journal of the Atmospheric Sciences, 37(3), 630–643. https://doi.org/10.1175/1520-0469(1980)037<0630:TSATRT>2.0.CO;2

Merlis, T. M., & Schneider, T. (2010). Atmospheric dynamics of Earth-like tidally locked aquaplanets. Journal of Advances in Modeling Earth Systems, 2(4), 13. https://doi.org/10.3894/james.2010.2.13

Monsi, M., & Saeki, T. (1953). Über den Lichtfaktor in den Pflanzengesellschaften und seine Bedeutung für die Stoffproduktion. Japanese Journal of Botany, 14, 22–52.

Monteith, J. L. (1965). Evaporation and environment. Symposia of the Society for Experimental Biology, 19, 205–234.

Moody, E. G., King, M. D., Schaaf, C. B., Hall, D. K., & Platnick, S. (2007). Northern Hemisphere five-year average (2000–2004) spectral albedos of surfaces in the presence of snow: Statistics computed from Terra MODIS land products. Remote Sensing of Environment, 111(2–3), 337–345.

Murray, C. D., & Dermott, S. F. (1999). Solar System Dynamics. Cambridge University Press. https://doi.org/10.1017/cbo9781139174817

Myhre, G., Highwood, E. J., Shine, K. P., & Stordal, F. (1998). New estimates of radiative forcing due to well mixed greenhouse gases. Geophysical Research Letters, 25(14), 2715–2718. https://doi.org/10.1029/98gl01908

Nansen, F. (1902). Oceanography of the North Polar Basin. The Norwegian North Polar Expedition 1893–1896: Scientific Results, 3(9). Longmans, Green and Co.

NASA (2021). CERES_EBAF_Ed4.1 data quality summary, version 3. NASA Langley Research Center. https://ceres.larc.nasa.gov/documents/DQ_summaries/CERES_EBAF_Ed4.1_DQS.pdf

Neelin, J. D., Peters, O., & Hales, K. (2009). The transition to strong convection. Journal of the Atmospheric Sciences, 66(8), 2367–2384. https://doi.org/10.1175/2009JAS2962.1

Niiler, P. P., & Kraus, E. B. (1977). One-dimensional models of the upper ocean. In E. B. Kraus (Ed.), Modelling and Prediction of the Upper Layers of the Ocean (pp. 143–172). Pergamon Press.

NOAA National Centers for Environmental Information. (2022). ETOPO 2022 15 Arc-Second Global Relief Model. NOAA National Centers for Environmental Information. https://doi.org/10.25921/fd45-gt74

Noilhan, J., & Planton, S. (1989). A simple parameterization of land surface processes for meteorological models. Monthly Weather Review, 117(3), 536–549.

North, G. R. (1975). Theory of energy-balance climate models. Journal of the Atmospheric Sciences, 32(11), 2033–2043. https://doi.org/10.1175/1520-0469(1975)032<2033:toebcm>2.0.co;2

North, G. R., & Coakley, J. A. (1979). Differences between seasonal and mean annual energy balance model calculations of climate and climate sensitivity. Journal of the Atmospheric Sciences, 36(7), 1189–1204.

North, G. R., Cahalan, R. F., & Coakley, J. A. (1981). Energy balance climate models. Reviews of Geophysics and Space Physics, 19(1), 91–121. https://doi.org/10.1029/rg019i001p00091

Otárola, A., et al. (2010). Thirty Meter Telescope site testing X: Precipitable water vapor. Publications of the Astronomical Society of the Pacific, 122(890), 470–484.

Parker, D. J., Burton, R. R., Diongue-Niang, A., Ellis, R. J., Felton, M., Taylor, C. M., Thorncroft, C. D., Bessemoulin, P., & Tompkins, A. M. (2005). The diurnal cycle of the West African monsoon circulation. Quarterly Journal of the Royal Meteorological Society, 131(611), 2839–2860.

Patankar, S. V. (1980). Numerical Heat Transfer and Fluid Flow. Hemisphere Publishing.

Pedlosky, J., Pratt, L. J., Spall, M. A., & Helfrich, K. R. (1997). Circulation around islands and ridges. Journal of Marine Research, 55(6), 1199–1251.

Peel, M. C., Finlayson, B. L., & McMahon, T. A. (2007). Updated world map of the Köppen-Geiger climate classification. Hydrology and Earth System Sciences, 11(5), 1633–1644. https://doi.org/10.5194/hess-11-1633-2007

Peixoto, J. P., & Oort, A. H. (1992). Physics of Climate. American Institute of Physics.

Penman, H. L. (1948). Natural evaporation from open water, bare soil and grass. Proceedings of the Royal Society of London. Series A, 193(1032), 120–145. https://doi.org/10.1098/rspa.1948.0037

Peters, O., & Neelin, J. D. (2006). Critical phenomena in atmospheric precipitation. Nature Physics, 2(6), 393–396. https://doi.org/10.1038/nphys314

Pierrehumbert, R. T. (2010). Principles of Planetary Climate. Cambridge University Press. https://doi.org/10.1017/cbo9780511780783

Pierrehumbert, R. T. (2011). A palette of climates for Gliese 581g. The Astrophysical Journal Letters, 726(1), L8. https://doi.org/10.1088/2041-8205/726/1/l8

Pierrehumbert, R. T., & Wyman, B. (1985). Upstream effects of mesoscale mountains. Journal of the Atmospheric Sciences, 42(10), 977–1003.

Polvani, L. M., & Sobel, A. H. (2002). The Hadley circulation and the weak temperature gradient approximation. Journal of the Atmospheric Sciences, 59(10), 1744–1752. https://doi.org/10.1175/1520-0469(2002)059<1744:THCATW>2.0.CO;2

Popp, M., & Eggl, S. (2017). Climate variations on Earth-like circumbinary planets. Nature Communications, 8, 14957. https://doi.org/10.1038/ncomms14957

Priestley, C. H. B., & Taylor, R. J. (1972). On the assessment of surface heat flux and evaporation using large-scale parameters. Monthly Weather Review, 100(2), 81–92. https://doi.org/10.1175/1520-0493(1972)100<0081:OTAOSH>2.3.CO;2

Rabatel, A., et al. (2013). Current state of glaciers in the tropical Andes: a multi-century perspective on glacier evolution and climate change. The Cryosphere, 7, 81–102. https://doi.org/10.5194/tc-7-81-2013

Rácz, Z., & Smith, R. K. (1999). The dynamics of heat lows. Quarterly Journal of the Royal Meteorological Society, 125(553), 225–252.

Ralph, E. A., & Niiler, P. P. (1999). Wind-driven currents in the tropical Pacific. Journal of Physical Oceanography, 29(9), 2121–2129.

Ramanathan, V., Cess, R. D., Harrison, E. F., Minnis, P., Barkstrom, B. R., Ahmad, E., & Hartmann, D. (1989). Cloud-radiative forcing and climate: Results from the Earth Radiation Budget Experiment. Science, 243(4887), 57–63. https://doi.org/10.1126/science.243.4887.57

Roach, C. J., Balwada, D., & Speer, K. (2018). Global observations of horizontal mixing from Argo float and surface drifter trajectories. Journal of Geophysical Research: Oceans, 123(7), 4560–4575. https://doi.org/10.1029/2018JC013750

Räisänen, P., et al. (2014). Evaluation of North Eurasian snow-off dates in the ECHAM5.4 atmospheric general circulation model. Geoscientific Model Development, 7, 3037–3057. https://doi.org/10.5194/gmd-7-3037-2014

Rančić, M., Purser, R. J., & Mesinger, F. (1996). A global shallow-water model using an expanded spherical cube: Gnomonic versus conformal coordinates. Quarterly Journal of the Royal Meteorological Society, 122(532), 959–982. https://doi.org/10.1002/qj.49712253209

Reeh, N. (1991). Parameterization of melt rate and surface temperature on the Greenland ice sheet. Polarforschung, 59(3), 113–128. https://doi.org/10.2312/polarforschung.59.3.113

Robinson, T. D., & Catling, D. C. (2012). An analytic radiative-convective model for planetary atmospheres. The Astrophysical Journal, 757(1), 104. https://doi.org/10.1088/0004-637X/757/1/104

Roe, G. H. (2005). Orographic precipitation. Annual Review of Earth and Planetary Sciences, 33, 645–671. https://doi.org/10.1146/annurev.earth.33.092203.122541

Roesch, A., Wild, M., Gilgen, H., & Ohmura, A. (2001). A new snow cover fraction parametrization for the ECHAM4 GCM. Climate Dynamics, 17(12), 933–946. https://doi.org/10.1007/s003820100153

Rolland, C. (2003). Spatial and seasonal variations of air temperature lapse rates in Alpine regions. Journal of Climate, 16(7), 1032–1046.

Röske, C., Birk, M., & Wagner, G. (2025). Water vapor self-continuum measurements in the infrared atmospheric window and ν2 band region (700–2000 cm⁻¹). Journal of Quantitative Spectroscopy and Radiative Transfer, 347, 109602. https://doi.org/10.1016/j.jqsrt.2025.109602

Ronchi, C., Iacono, R., & Paolucci, P. S. (1996). The "cubed sphere": A new method for the solution of partial differential equations in spherical geometry. Journal of Computational Physics, 124(1), 93–114. https://doi.org/10.1006/jcph.1996.0047

Rossow, W. B., & Schiffer, R. A. (1999). Advances in understanding clouds from ISCCP. Bulletin of the American Meteorological Society, 80(11), 2261–2287. https://doi.org/10.1175/1520-0477(1999)080<2261:AIUCFI>2.0.CO;2

Rosch, J., Heus, T., Brueck, M., Salzmann, M., Mülmenstädt, J., Schlemmer, L., & Quaas, J. (2015). Analysis of diagnostic climate model cloud parameterisations using large-eddy simulations. Quarterly Journal of the Royal Meteorological Society, 141(691), 2199–2205. https://doi.org/10.1002/qj.2515

Saad, Y. (2003). Iterative Methods for Sparse Linear Systems (2nd ed.). SIAM. https://doi.org/10.1137/1.9780898718003

Saad, Y., & Schultz, M. H. (1986). GMRES: A generalized minimal residual algorithm for solving nonsymmetric linear systems. SIAM Journal on Scientific and Statistical Computing, 7(3), 856–869. https://doi.org/10.1137/0907058

Schiro, K. A., Neelin, J. D., Adams, D. K., & Lintner, B. R. (2016). Deep convection and column water vapor over tropical land versus tropical ocean: A comparison between the Amazon and the tropical western Pacific. Journal of the Atmospheric Sciences, 73(10), 4043–4063.

Seager, R., Battisti, D. S., Yin, J., Gordon, N., Naik, N., Clement, A. C., & Cane, M. A. (2002). Is the Gulf Stream responsible for Europe's mild winters? Quarterly Journal of the Royal Meteorological Society, 128(586), 2563–2586. https://doi.org/10.1256/qj.01.128

Sheppard, P. A. (1956). Airflow over mountains. Quarterly Journal of the Royal Meteorological Society, 82(354), 528–529.

Shettle, E. P., & Weinman, J. A. (1970). The transfer of solar irradiance through inhomogeneous turbid atmospheres evaluated by Eddington's approximation. Journal of the Atmospheric Sciences, 27(7), 1048–1055.

Shu, C.-W., & Osher, S. (1988). Efficient implementation of essentially non-oscillatory shock-capturing schemes. Journal of Computational Physics, 77(2), 439–471. https://doi.org/10.1016/0021-9991(88)90177-5

Slingo, J. M. (1987). The development and verification of a cloud prediction scheme for the ECMWF model. Quarterly Journal of the Royal Meteorological Society, 113(477), 899–927. https://doi.org/10.1002/qj.49711347710

Smith, R. B. (1979). The influence of mountains on the atmosphere. Advances in Geophysics, 21, 87–230.

Stevens, B., Duan, J., McWilliams, J. C., Münnich, M., & Neelin, J. D. (2002). Entrainment, Rayleigh friction, and boundary layer winds over the tropical Pacific. Journal of Climate, 15(1), 30–44.

Stone, P. H. (1972). A simplified radiative-dynamical model for the static stability of rotating atmospheres. Journal of the Atmospheric Sciences, 29(3), 405–418. https://doi.org/10.1175/1520-0469(1972)029<0405:ASRDMF>2.0.CO;2

Stull, R. B. (1988). An Introduction to Boundary Layer Meteorology. Kluwer Academic Publishers. https://doi.org/10.1007/978-94-009-3027-8

Stull, R. (2011). Wet-bulb temperature from relative humidity and air temperature. Journal of Applied Meteorology and Climatology, 50(11), 2267–2269. https://doi.org/10.1175/JAMC-D-11-0143.1

Séférian, R., Baek, S., Boucher, O., Dufresne, J.-L., Decharme, B., Saint-Martin, D., & Roehrig, R. (2018). An interactive ocean surface albedo scheme (OSAv1.0): formulation and evaluation in ARPEGE-Climat (V6.1) and LMDZ (V5A). Geoscientific Model Development, 11(1), 321–338. https://doi.org/10.5194/gmd-11-321-2018

Sellers, W. D. (1969). A global climatic model based on the energy balance of the earth-atmosphere system. Journal of Applied Meteorology, 8(3), 392–400. https://doi.org/10.1175/1520-0450(1969)008<0392:agcmbo>2.0.co;2

Serreze, M. C., Barrett, A. P., Slater, A. G., Steele, M., Zhang, J., & Trenberth, K. E. (2007). The large-scale energy budget of the Arctic. Journal of Geophysical Research: Atmospheres, 112, D11122. https://doi.org/10.1029/2006JD008230

Shields, A. L., Meadows, V. S., Bitz, C. M., Pierrehumbert, R. T., Joshi, M. M., & Robinson, T. D. (2013). The effect of host star spectral energy distribution and ice-albedo feedback on the climate of extrasolar planets. Astrobiology, 13(8), 715–739. https://doi.org/10.1089/ast.2012.0961

Showman, A. P., Wordsworth, R. D., Merlis, T. M., & Kaspi, Y. (2013). Atmospheric circulation of terrestrial exoplanets. In S. J. Mackwell, A. A. Simon-Miller, J. W. Harder, & M. A. Bullock (Eds.), Comparative Climatology of Terrestrial Planets (pp. 277–326). University of Arizona Press. https://doi.org/10.2458/azu_uapress_9780816530595-ch12

Smith, R. N. B. (1990). A scheme for predicting layer clouds and their water content in a general circulation model. Quarterly Journal of the Royal Meteorological Society, 116(492), 435–460. https://doi.org/10.1002/qj.49711649210

Smith, R. B., & Barstad, I. (2004). A linear theory of orographic precipitation. Journal of the Atmospheric Sciences, 61(12), 1377–1391. https://doi.org/10.1175/1520-0469(2004)061<1377:altoop>2.0.co;2

Sobel, A. H., & Bretherton, C. S. (2000). Modeling tropical precipitation in a single column. Journal of Climate, 13(24), 4378–4392. https://doi.org/10.1175/1520-0442(2000)013<4378:MTPIAS>2.0.CO;2

Spiegel, D. S., Menou, K., & Scharf, C. A. (2008). Habitable climates. The Astrophysical Journal, 681(2), 1609–1623. https://doi.org/10.1086/588089

Stommel, H. (1948). The westward intensification of wind-driven ocean currents. Transactions, American Geophysical Union, 29(2), 202–206. https://doi.org/10.1029/tr029i002p00202

Stull, R. (2017). Practical Meteorology: An Algebra-based Survey of Atmospheric Science (v1.02). University of British Columbia. https://www.eoas.ubc.ca/books/Practical_Meteorology/

Sverdrup, H. U. (1947). Wind-driven currents in a baroclinic ocean; with application to the equatorial currents of the eastern Pacific. Proceedings of the National Academy of Sciences, 33(11), 318–326. https://doi.org/10.1073/pnas.33.11.318

Tennekes, H. (1973). A model for the dynamics of the inversion above a convective boundary layer. Journal of the Atmospheric Sciences, 30(4), 558–567.

Thorndike, A. S. (1992). A toy model linking atmospheric thermal radiation and sea ice growth. Journal of Geophysical Research: Oceans, 97(C6), 9401–9410.

Thornthwaite, C. W. (1948). An approach toward a rational classification of climate. Geographical Review, 38(1), 55–94. https://doi.org/10.2307/210739

Tobler, W. R. (1979). Smooth pycnophylactic interpolation for geographical regions. Journal of the American Statistical Association, 74(367), 519–530. https://doi.org/10.1080/01621459.1979.10481647

Trenberth, K. E. (1991). Storm tracks in the Southern Hemisphere. Journal of the Atmospheric Sciences, 48(19), 2159–2178.

Trenberth, K. E., Fasullo, J. T., & Kiehl, J. (2009). Earth's global energy budget. Bulletin of the American Meteorological Society, 90(3), 311–323. https://doi.org/10.1175/2008BAMS2634.1

Trenberth, K. E., & Stepaniak, D. P. (2003). Seamless poleward atmospheric energy transports and implications for the Hadley circulation. Journal of Climate, 16(22), 3706–3722.

Trottenberg, U., Oosterlee, C. W., & Schüller, A. (2001). Multigrid. Academic Press.

Tsvetsinskaya, E. A., Schaaf, C. B., Gao, F., Strahler, A. H., Dickinson, R. E., Zeng, X., & Lucht, W. (2002). Relating MODIS-derived surface albedo to soils and rock types over Northern Africa and the Arabian peninsula. Geophysical Research Letters, 29(9), 1353.

UNEP. (1992). World Atlas of Desertification (N. Middleton & D. S. G. Thomas, Eds.). Edward Arnold.

Vallis, G. K. (2017). Atmospheric and Oceanic Fluid Dynamics (2nd ed.). Cambridge University Press. https://doi.org/10.1017/9781107588417

van der Vorst, H. A. (1992). Bi-CGSTAB: A fast and smoothly converging variant of Bi-CG for the solution of nonsymmetric linear systems. SIAM Journal on Scientific and Statistical Computing, 13(2), 631–644. https://doi.org/10.1137/0913035

Wagner, T. J. W., & Eisenman, I. (2015). How climate model complexity influences sea ice stability. Journal of Climate, 28(10), 3998–4014. https://doi.org/10.1175/JCLI-D-14-00654.1

Wang-Erlandsson, L., Bastiaanssen, W. G. M., Gao, H., Jägermeyr, J., Senay, G. B., van Dijk, A. I. J. M., Guerschman, J. P., Keys, P. W., Gordon, L. J., & Savenije, H. H. G. (2016). Global root zone storage capacity from satellite-based evaporation. Hydrology and Earth System Sciences, 20(4), 1459–1481.

Widger, W. K., & Woodall, M. P. (1976). Integration of the Planck blackbody radiation function. Bulletin of the American Meteorological Society, 57(10), 1217–1219. https://doi.org/10.1175/1520-0477(1976)057<1217:iotpbr>2.0.co;2

Wild, M., Folini, D., Schär, C., Loeb, N., Dutton, E. G., & König-Langlo, G. (2013). The global energy balance from a surface perspective. Climate Dynamics, 40(11–12), 3107–3134. https://doi.org/10.1007/s00382-012-1569-8

Williams, D. M., & Kasting, J. F. (1997). Habitable planets with high obliquities. Icarus, 129(1), 254–267. https://doi.org/10.1006/icar.1997.5759

Willmott, C. J., Rowe, C. M., & Mintz, Y. (1985). Climatology of the terrestrial seasonal water cycle. Journal of Climatology, 5(6), 589–606. https://doi.org/10.1002/joc.3370050602

Yang, J., Cowan, N. B., & Abbot, D. S. (2013). Stabilizing cloud feedback dramatically expands the habitable zone of tidally locked planets. The Astrophysical Journal Letters, 771(2), L45. https://doi.org/10.1088/2041-8205/771/2/l45
