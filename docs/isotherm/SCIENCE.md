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

At `A_max`, the open water stands for the leads that the motion of the pack opens. If the new ice of a step closes the leads up to `A_max`, new ice covers the leads. Its thickness is spread evenly from 0 to `h_0`, as the young ice of a thickness distribution (Thorndike et al. 1975), and it has no snow. Its surface has no heat capacity. With the conductance `k_i / h` of the ice, the air sensitivity `c = ∂(F + W)/∂T`, and the net heat `R` of the open water at `T_f`, the mean flux over the thicknesses is:

```
q = E R,   E = ln(1 + x) / x,   x = c h_0 / k_i
```

The mean of `1 / (k_i / h + c)` over the thicknesses is `(1 − E) / c`, so the step of the surface stays implicit and keeps the energy. The mean surface of the new ice is `R (1 − E) / c` colder than `T_f`, and the window infrared `W` to space leaves it at that temperature. Without this cover, the open water at `A_max` loses heat all winter as at `T_f`, and the floes grow with no limit. A check counts the share of the volume of the sea ice in floes thicker than 10 m. Its first target is 10 %.

Snow falls on the floes as on land. It covers a share `h_s / (h_s + 0.02 m)` of the floes, Eq. 34 of Briegleb et al. (2004), p. 20. The snow has a density of 330 kg/m³ and a conductivity of 0.31 W/(m K), and the ice has a conductivity of 2.0 W/(m K), from the list of constants of Briegleb et al., p. 65.

The mixed layer carries heat between the sea cells, with no flux across a coast.

```
C_ocean dT/dt = … + ∇·(C_ocean K_o ∇T)
```

A cell under ice holds its water at `T_f`, and the heat that reaches it melts the ice from below. `K_o = 2.6 × 10³ m²/s` is the global mean eddy diffusivity at the surface of Roach et al. (2018), from pairs of drifters. The diffusion stands for the eddies only, because the gyres and the Ekman transport carry the rest of the heat. The flux between two cells uses the difference of their temperatures over the distance between their centers, so the diffusion conserves heat and its matrix is symmetric. Conjugate gradients with a Jacobi preconditioner solve it after the step of the air, to a relative residual of 10⁻¹⁰.

On the GPU, a Chebyshev iteration with a Jacobi preconditioner solves the diffusion, because it needs no sums over all cells. The unknown is the change of the temperature of each open cell. With the preconditioner, the eigenvalues of the system are in `[1 − s, 1 + s]`. `s` is the largest share of the edge terms in the diagonal of a sea cell, with the edges to all its sea neighbors. Thus the bound holds for each state of the ice. The iteration count decreases the error by a factor of 2 × 10⁶, with at most 200 iterations. The Earth preset needs 6 iterations at `n = 32` and 33 at `n = 256`.

Sources: Hibler and Ackley (1982), Thorndike et al. (1975), Hibler (1979), Briegleb et al. (2004), ECMWF (2021), Saad (2003), Roach et al. (2018).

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

`G` is the difference of the mean air temperature at sea level between the bands 25° to 35° and 45° to 55° of the hemisphere, over the distance between them. An edge between the hemispheres takes the mean of their two values. The exponent of Lu et al., 3, gives an Arctic that takes in about 155 W/m² in winter. The energy budget of the north polar cap of Serreze et al. (2007), Table 1, is a convergence of about 110 W/m² in winter and 94 W/m² in summer. The wind of the section "Transport of heat by the wind" carries a part of that heat, so `n = 2` is tuned to the checks of the Earth preset. `D_0 = 0.88 × 10⁶ m²/s` at `G_0 = 6.3 × 10⁻⁶ K/m` is tuned to the checks of the Earth preset. Hwang and Frierson (2010) give `1.06 × 10⁶ m²/s` for a model without an ice-albedo feedback. Lu et al. tested the form in an energy balance model of the yearly mean, not of the seasons.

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

This is Eq. 3.88 of ECMWF (2021), p. 51, with a neutral profile. `z_2` is 2 m, and `z_n` is the height of the air. Tier 1 has no roughness lengths, so `w = 0.55` is tuned to the checks of the Earth preset. Over sea ice, the floes and the open water each give a surface air temperature, weighted by their shares. The humidity 2 m above a tile follows the same profile, `q_2m = q_a + (1 − w) E / c`, with the evaporation `E = c β (q_s − q_a)` and the exchange `c` of the tile (Geleyn 1988). In tier 2, the humidity 2 m above a land cell with evaporation follows this profile, with `c = k_g / c_p`. It is an output only. A high plateau absorbs sunlight on its ground, so its ground and its surface air are warmer than the free air at the same height.

The view, the readouts, and the export show the temperature at the resolution of the terrain. On the Earth, a cell of the grid of 32 is about 300 km wide, and the terrain has many more texels than the grid. A texel takes the temperature at sea level from a cubic B-spline over the 4 by 4 cells around it, less `Γ` times its height:

```
T_sl,c = T_c + Γ z_c
T(x) = Σ_c w_c(x) T_sl,c − Γ z(x)
```

`T_c` is the surface air temperature of cell `c` at its mean height `z_c`. `z(x)` is the height of the texel above the sea level, and a sea texel has the height 0. `w_c` is the weight of the uniform cubic B-spline at the center of cell `c`, on the cube face, and the weights add up to 1. The CHELSA climatology of Karger et al. (2017) uses this method: the temperature at sea level comes from a coarse field, and a lapse rate takes it to the height of the fine terrain. This source is not yet checked against its full text.

A land texel uses only the land cells of the 16 cells, and a sea texel uses only the sea cells. The weights of those cells are scaled to a sum of 1, so a coast has no band of mixed temperatures. If the cells of the kind of the texel have less than 5 % of the weight, the mean over all 16 cells gives the rest, in proportion.

Sources: Stull (2017), ECMWF (2021), Geleyn (1988), Karger et al. (2017).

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
| Exponent of the gradient in `D` | 2 | Tuned to the checks of the Earth preset, with the transport of heat by the wind |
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
| Rotation rate and gravity of the Earth `Ω_E`, `g_E` | 7.292 × 10⁻⁵ rad/s, 9.81 m/s² | Physical constants |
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

The air has two layers of constant potential temperature under a rigid lid. The zonal model gives the zonal means on bands of 2° of latitude. The damped mode gives the part that varies with longitude. The sea-level pressure and the wind at 10 m of a cell are the sums of the two parts:

```
p = p_s + p_z(φ) + p_d
u_10 = c_s u₂ ê + v_10 n̂ + u_10,d
```

`ê` and `n̂` are the unit vectors east and north. `c_s` and `v_10` are in the section "Eddies of the zonal model".

The depth of the two layers is `H = 10 km (R T_ref / g) / H_s,E`, with the reference temperature `T_ref = 288.15 K` and the scale height of the Earth `H_s,E = R T_ref / (9.80665 m/s²)`. The lower layer has the depth `h₂`, and the upper layer has the depth `h₁ = H − h₂`. The interface relaxes to `h2e`, which rises by `s` for each kelvin that the band is colder than the mean of the sphere. `s = 140 m/K` on the Earth, and it scales with `H`. The section "Eddies of the zonal model" gives `h2e`, the relaxation, and the drag. `H = 10 km` and `s = 140 m/K` are tuned.

```
g′ = g H / (θ₀ s)
ρ = p_s / (R θ₀)
c = sqrt(g′ H / 4)
```

`θ₀` is the area mean of the zonal-mean sea-level temperature of the step. `g′` is the reduced gravity, with the jump `H / s` of the potential temperature between the layers, about 71 K on the Earth. `ρ` is the density of the air at the surface. `c` is the speed of the internal gravity wave of the two layers, 78 m/s on the Earth.

The zonal model steps the east winds `u₁` and `u₂`, the depth `h₂`, and the shear `v_b = v₂ − v₁` of the north wind. The lid has no flow of the whole column, so `v₂ = h₁ v_b / H` and `v₁ = −h₂ v_b / H` (Vallis 2017):

```
∂h₂/∂t = −∇·(h₂ v₂) − w*,   w* = (h₂ − h2e) / τ_r
∂u_i/∂t = (f + ζ_i) v_i + E_i + X_i − r_i u_i + ν ∇² u_i
∂v_b/∂t = R₂ − R₁ − g′ ∂h₂/∂y + ν_v ∂²v_b/∂y²
R_i = −(f + u_i tan φ / a) u_i − r_i v_i
```

`f` is the Coriolis parameter, `ζ_i` is the relative vorticity of layer `i`, `E_i` is the force of the eddies, and `r_i` is the drag. `X_i` is the momentum that the mass flux `w*` carries from the layer that it leaves. `ν = 2 × 10⁵ m²/s` and `ν_v = 10⁶ m²/s` are the diffusion of the east winds and of `v_b`. They are numerical choices.

The pressure of the lid balances the north wind of the column:

```
∂p_lid/∂y = ρ (h₁ R₁ + h₂ (R₂ − g′ ∂h₂/∂y)) / H
p_z = p_lid + ρ g′ (h₂ − H/2) − mean
```

`mean` is the area mean, so the mean of `p_z` over the sphere is 0.

The damped mode is the steady, linear, damped response of the two layers to the temperature that varies with longitude, as in the models of Gill (1980) and Lindzen and Nigam (1987). The model solves it on a coarse grid. The face size of that grid is the largest divisor of the face size of the model up to 32. A spline carries its wind and its pressure to the grid of the model.

```
η / τ + (H/4) ∇·u_b = η_e / τ
ε u_b + f k × u_b = −g′ ∇η
η_e = 0.4 H tanh(−s T'' / 0.4 H)
ε = (r + r₁) / 2
u_10,d = c_s,sea u_b / 2
p_d = ρ g′ η / 2
```

`η` is the rise of the interface, `u_b` is the difference of the winds of the two layers, and `k` is the unit vector up. `T''` and the drag `r` of the lower layer are in the section "Forcing of the damped mode". `τ = 3 days (p_s / p₀)` is the damping time of the interface. `r₁ = 1 / (40 days)` is the drag of the upper layer. `τ` and `r₁` are tuned. The wind of the lower layer is `u_b / 2`, and `c_s,sea = 0.8` brings it to 10 m. `η` has no zonal mean.

Sources: Vallis (2017), Gill (1980), Lindzen and Nigam (1987), Holton and Hakim (2013).

### Rotation

The rotation rate `Ω` enters the air through the Coriolis parameter `f = 2Ω sin φ` and the deformation radius `L_R = c / |f|`, at most `0.33 a`. The eddy diffusivity scales with `L_R` at 45°. The same equations hold for every rotation rate. A tidally locked world has its day side and its night side in the temperature of tier 1, and the damped mode responds to them.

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

`P` is the sum over the column of the eddy flux of potential vorticity. In the residual-mean form, it is the convergence of the eddy flux of momentum, and in a steady state it equals the stress at the surface (Green 1970; Vallis 2017). The eddies make wave activity `G` where they grow. The Rossby waves carry it away and break near their critical latitudes, mostly toward the equator (Held 1975; Held 2000). `B` puts the wave activity of each band at a distance of `3.5 L_R`, with a Gaussian of half that width: 0.8 toward the equator, at most 0.8 of the way, and 0.2 toward the pole. The waves break on their own side of the equator, so `B` stays in the hemisphere of the source. The weights keep `Σ cos²φ B = Σ cos²φ G` in each hemisphere, so the eddies conserve the angular momentum of each hemisphere. Momentum thus converges where the eddies grow, which gives the westerlies, and diverges in the subtropics, which gives the trade winds. The shares 0.8 and 0.2, the bound of 0.8 of the way, the width of the Gaussian, the bound 1.6 of the mixing length, and the bound `0.33 a` of `L_R` are tuned.

The upper layer has no drag. The drag of the lower layer is `(1/4 days)(1 + 3 l)`, with `l` the share of land. The factor 4 of land is tuned, inside the ratio of the drag coefficients of land and sea of the section "Forcing of the damped mode". The drag of Held and Suarez (1994) is 1/day at the surface and 0 above σ = 0.7, which is about 1/3 days over the lower half of the air. The drag on a column, `ρ_s C_D |v| u`, over its mass, `p_s / g`, does not depend on `p_s`. The interface relaxes in `5 days (p_s / p₀)`, and at least in `H / (1 m/s)`, the time in which convective plumes of about 1 m/s cross the layers (Stull 1988). The interface is `H/2 + 0.4 H tanh(x / 0.4 H)` with `x = −s (T − ⟨T⟩)`, so that it stays between the ground and the lid. The damped mode bounds its interface in the same way.

The north wind at 10 m carries the Eulerian mean flux of the lower layer in the boundary layer: `v_10 = (v₂ h₂ + F_s / f) / (0.15 H)`. The east wind at 10 m is `c_s u₂`, because the wind slows in the surface layer. The log wind law `u(z) ∝ ln(z / z₀)` (Stull 1988) gives `c_s = ln(10 m / z₀) / ln(h / z₀)`. `h = 150 m` is the top of the surface layer, which is about the lowest 10 % of the boundary layer of 1.5 km (Stull 1988, Section 1.3). The roughness length `z₀` is 0.2 mm over the sea, so `c_s = 0.8`. Over land, `z₀` is 0.1 m, the value of farmland in the table of roughness lengths of Stull (1988), so `c_s = 0.63`. The law takes the same wind at `h` over land and over the sea. Over rough ground, the wind at `h` is slower than over the sea (the geostrophic drag law, Garratt 1992), so 0.63 is an upper bound. Only the zonal-mean east wind takes `c_s`. The jump of `c_s` at a coast gives a convergence of the wind, and thus a vertical speed in the section "Clouds". For an east wind of 10 m/s across a coast at the grid of 32, with cells of about 310 km, this speed is about 0.008 m/s. It depends on the grid. `v₂` is the residual wind, and `F_s / f = D ∂y ĥ` is the eddy flux of the depth with the sign reversed, so the surface flow of the Ferrel cell is poleward. Equatorward of the bound of the mixing length, this flux falls to 0 with `|f|`, as the form stress does. `0.15 H` is 1.5 km on the Earth.

The zonal model steps in sub-steps. Each sub-step is a three-stage Runge-Kutta step that keeps the total variation (Shu and Osher 1988).

The damped mode, which gives the wind and the pressure that vary with longitude, is solved with restarted GMRES (Saad and Schultz 1986), with one V-cycle as the preconditioner, to a relative residual of 10⁻⁶. The wind of the damped mode takes the gradient of `η` from a weighted least-squares fit of a quadratic to the cells around each cell (the 4 neighbors and the cells at the corners, 4 or, at a corner of the cube, 3). Its error is of second order on each cell. Its pressure at the ground is `ρ g′ η / 2`: under a rigid lid with no flow of the whole column, a rise `η` of the interface changes the pressure at the ground by `ρ g′ η h₁ / H`.

Sources: Gent and McWilliams (1990), Green (1970), Held (1975), Held (2000), Held and Larichev (1996), Held and Suarez (1994), Saad and Schultz (1986), Shu and Osher (1988), Stone (1972), Stull (1988), Vallis (2017).

### Forcing of the damped mode

The damped mode responds to the temperature of each of its cells, less the zonal mean. The forcing temperature is the sea-level temperature `T` plus the equivalent temperature of the latent heat of the rain:

```
T_f = T + τ L_v P̄ g / (c_p p_s)
P̄ ← P̄ + (Δt / τ_m) (P − P̄)
```

The latent heat of the rain heats the free troposphere, and this heating drives the circulation, as in Gill (1980). The equivalent temperature is the warming of the column by that heat in the time `τ = 3 days (p_s / p₀)`, the damping time of the interface of the damped mode. `P̄` is a running mean of the rain of each cell, with the memory `τ_m = 5 days`. `τ_m` is tuned.

The mean of `T_f` over the model cells in a cell of the damped mode, less its zonal mean, is the anomaly `T'`. A warm anomaly over land has the weight `w_L`, from the lifting condensation level of Lawrence (2005):

```
z_LCL = 125 m/K (T − T_d) = 25 m (100 − RH)
w_L = clamp(z_LCL / 500 m, 1, 3.5)
```

`RH` is the relative humidity in percent at the height of the cell, from `q_z` and the free air `T − Γ z`. A cold anomaly, and an anomaly over the sea, have the weight 1. A cell of the damped mode takes the mean weight of its model cells, by area, and the zonal mean is then taken off again. The pressure that a warm boundary layer makes at the ground grows with the depth of the warm layer (Lindzen and Nigam 1987; Back and Bretherton 2009). Dry convection reaches the LCL, so over dry land the warm layer is deep. Over deserts, the dry convective layer is several km deep (Gamo 1996; Cuesta et al. 2008), and over land the boundary layer is deeper in dry regions (McGrath-Spangler and Denning 2013). The reference height of 500 m and the bounds 1 and 3.5 are tuned.

The mean wind carries the forcing downstream along each row of latitude of the grid of the damped mode:

```
T''(x) = Σ_j A_j e^(−d_j / L) T'_j / Σ_j A_j e^(−d_j / L)
L = k |ū| τ,   ū = (u₁ + u₂) / 2
```

`d_j` is the distance downstream from cell `j` to `x` along the circle of latitude, and `A_j` is the area of cell `j`. `ū` is the mean of the zonal winds of the two layers at the latitude of the row, by linear interpolation between the bands. This is the steady solution of `(1/τ + ū ∂/∂x) T'' = T' / τ`. Shallow heating outside the tropics is balanced by the advection of the mean flow, so the response lies downstream of the heating (Held 1983). `k = 0.7` is tuned. A row with fewer than 3 cells, or with `L` below 10⁻³ of the length of the circle, keeps `T'`. The zonal mean of `T''` is taken off again.

The wind of the lower layer of the damped mode has a linear friction:

```
r = r_s (1 + (c_L − 1) l)
r_s = 4 / (2 days)
```

`l` is the share of land of the cell and its neighbors: half its own share plus 1/8 of the share of each of its 4 neighbors. `r_s` is a damping time of half a day. A boundary layer with entrainment over the tropical sea damps its wind in about that time (Stevens et al. 2002, as used by Back and Bretherton 2009). The models of Gill (1980) and Lindzen and Nigam (1987) also damp the wind of the boundary layer linearly. The factor 4 on `1 / (2 days)` is tuned. Over land, the drag coefficient of neutral air at 10 m is `C_D = [κ_v / ln(10 m / z₀)]²`, with the von Kármán constant `κ_v = 0.4`. For roughness lengths `z₀` of 0.03 to 0.2 m, `C_D` is 4.7 × 10⁻³ to 1.05 × 10⁻², or 3.6 to 8 times the drag coefficient of about 1.3 × 10⁻³ of the sea (Garratt 1977). `c_L = 4` is tuned inside that range.

Sources: Gill (1980), Lawrence (2005), Lindzen and Nigam (1987), Back and Bretherton (2009), Gamo (1996), Cuesta et al. (2008), McGrath-Spangler and Denning (2013), Held (1983), Stevens et al. (2002), Garratt (1977).

### Transport of heat by the wind

The wind of the lower layer carries the heat of the boundary layer of each column. Only the rotational part of the wind carries it, so a uniform temperature stays uniform. The streamfunction `ψ` of the rotational part has two parts. The zonal wind `u₂` of the lower layer gives `ψ_z = −a ∫ u₂ dφ`, from the south pole. The wind of the lower layer of the damped mode, the wind at 10 m over `c_s`, gives `ψ_d` from its vorticity `ζ` (Holton and Hakim 2013):

```
∇² ψ_d = ζ
ψ = ψ_z + ψ_d
```

The vorticity of a cell of the damped mode is the circulation of the wind at the midpoints of its edges over its area. One solve of GMRES with one V-cycle as the preconditioner gives `ψ_d`, to a relative residual of 10⁻¹⁰. The meridional wind of the zonal model has no rotational part, so it carries no heat.

The flux of an edge is `ψ` at its end minus `ψ` at its start, as on the C grid of Arakawa and Lamb (1977). `ψ` at a corner is the mean of the cells that meet there. The fluxes of a cell thus sum to 0, and both cells of an edge use the same flux. The step is a first-order upwind step in flux form:

```
C_i ∂T_i/∂t = −(C_m / A_i) Σ_k Φ_k T_up
C_m = (p_s c_p / g) (1 − exp(−H_bl / H_s))
```

`Φ_k` is the flux of edge `k` out of the cell, `T_up` is the temperature of the cell upwind of the edge, and `A_i` is the area of the cell. `C_m` is the heat capacity of the air below the top of the boundary layer, `H_bl = 1.5 km`, with the scale height `H_s = R T_0 / g`. Stull (2017), p. 690, gives a depth of 200 m to 4 km for the boundary layer. The land and sea contrast of the temperature in winter is shallow, so the air above the boundary layer carries less of it. `C_i` is the heat capacity of the air, plus that of the mixed layer of the sea over open water. The ground and the floes keep their own temperatures. The sum of `A_i C_i T_i` thus changes only by round-off. The sub-steps keep the outflow of each cell in one sub-step at most 0.8 of its air, with at most 32 sub-steps. The count comes from `ψ` on the grid of the damped mode, times the ratio of the grids.

The diffusion of the moist static energy already carries the zonal-mean heat transport. So the step then takes the least-squares fit of the bands from the change of heat of each cell, as the damped mode does for its forcing. The change thus has no zonal mean.

Sources: Holton and Hakim (2013), Arakawa and Lamb (1977), Stull (2017).

### Humidity and evaporation

The air of each cell has the specific humidity `q`, in kg/kg. The column of air above a cell holds the water `C q`, in kg/m²:

```
C = ρ_a H_q m(z)
ρ_a = p_s / (R_d T_0)
```

`H_q = 2,400 m` is the scale height of water vapor. Hartmann (2016) gives about 2 km. `H_q` is tuned inside 1,500 to 2,500 m. `ρ_a` is the density of the air at sea level, the same in all cells. `m(z)` is the share of the mass of the air above the mean height `z` of the cell, from the section "Snow, ice, and albedo feedback". A high cell thus holds less water above it. The column of a cell does not change in time, so the water of the air is conserved. On the Earth, `C q` is 24 kg/m² at sea level with `q = 0.01`.

The winds carry the humidity, and the eddies mix it:

```
C ∂q/∂t = −∇·(ρ_a H_t m_e q u) + ∇·((p_s / g) D_m s_q m_e ∇q) + E − P
```

`u` is the surface wind of the step. `H_t = 1,500 m` is the depth of the air that the surface wind moves, the depth `H_bl` of the boundary layer of the model. The return flow above that air carries less water, so `H_t` is less than `H_q`. `H_t` is tuned. `m_e` is the smaller `m` of the two cells of an edge. Only the air above both cells crosses the edge, so a plateau takes less water from the low ground beside it.

The second term is the mixing of the vapor by the eddies, as the flux `(p_s / g) D_m ∇q` of the moist eddy diffusivity `D_m` of Armour et al. (2019, Sect. 2c). `D_m = 0.96 × 10⁶ m²/s` is tuned. `s_q` gives the diffusivity its shape in latitude. An eddy diffusivity is the growth rate of the eddies times the square of their mixing length, `σ L²` (Green 1970; Stone 1972; Held and Larichev 1996). The Eady growth rate `σ` scales with `f (u₁ − u₂)`, and `L = min(L_R, 1.6 L_R,45)`, as in the section "Eddies of the zonal model", scales with `1 / max(|f|, f₄₅ / 1.6)`:

```
x(φ) = |f| max(u₁ − u₂, 0) / max(|f|, f₄₅ / 1.6)²
s_q = min(x̃ / x̃_max, 1)ⁿ
```

`u₁ − u₂` is the shear of the zonal winds of the two layers, in the sense of the rotation. `x` is the mean over bands of 5° of latitude. A band with no cell takes the mean of the nearest bands with cells on each side. `x̃` is `x` at the edges of the bands, as the mean of the two bands, smoothed with a 1-2-1 filter. `x̃_max` is the largest `x̃` of each hemisphere within 80° of the equator. The bound of 80° is tuned. `n = 1` gives the shape of the mixing length, `σ L²` (Green 1970; Stone 1972). Each edge of the grid takes `s_q` at the latitude of its midpoint, by linear interpolation.

The transport is a first-order upwind step in flux form, so the water is conserved. The wind through an edge is the mean of the winds that the two cells reconstruct at the midpoint of the edge with their least-squares gradients. The convergence of the wind brings water to a cell. The sub-steps keep the outflow of each cell in one sub-step at most all of its water, with the mean wind of the month before. A sub-step never takes more than the water of a cell.

The diffusion is an explicit step in flux form. The flux through an edge is `(p_s / g) D_m s_q m_e` times the difference of `q` over the distance between the centers of the two cells. Each flux leaves one cell and enters the other, so the step keeps the water. The sub-steps keep the sum of the rates of each cell in one sub-step at most 0.4. A `q` below 0 then goes to 0, and one factor on `q` in all cells gives back the water of the air before that bound.

Over the open water of a sea cell, the evaporation follows the bulk formula:

```
E = ρ_a C_E f_h sqrt(|u|² + u_e² + w_g²) (1 − a) (q_s(T) − q)
u_e = 0.31 max(u₁ − u₂, 0) min(1, 1.6 |f| / f₄₅)
```

`u_e` is the speed of the synoptic eddies. Their growth rate is the Eady growth rate `0.31 f (u₁ − u₂) / (N H)` (Eady 1949; Lindzen and Farrell 1980), and their speed is that rate times their mixing length `L` (Held and Larichev 1996). With `N H / f = L_R`, this is `0.31 (u₁ − u₂) L / L_R`, and `L / L_R = min(1, 1.6 |f| / f₄₅)`, as in the zonal model. The shear `u₁ − u₂` is in the sense of the rotation. `C_E = 1.3 × 10⁻³` is the bulk transfer coefficient of water vapor. DeCosmo et al. (1996) give a mean of 1.2 × 10⁻³ over the sea, with a spread of about 25 %. `w_g = 5 m/s` is the gust speed of the section "Ocean currents". `a` is the share of the cell under sea ice, and `T` is the temperature of the open water. `f_h` is the factor of the Humidity setting of the Air card: 0.5 for Drier, 1 for Earth-like, and 1.5 for Wetter. `f_h` multiplies `C_E`, so a wetter world evaporates more and rains more.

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
A = max(0, S_s + F_o + max(0, −C_s ΔT / Δt))
```

`α = 1.26` is the factor of Priestley and Taylor (1972) for a wet surface. `ε` is the ratio `s / γ` of the slope of the saturation to the psychrometric constant, at the temperature of the water. Above about 30 °C, `α ε / (1 + ε)` is above 1, and the factor 1 keeps `L_v E` at most `A`. `S_s` is the light that the open water absorbs in the step. `F_o` is the heat that the currents, the diffusion of the mixed layer, and the convective mixing of the deep layer (Codron 2012, Sect. 2.3) bring to the cell in the step, from the section "Ocean currents". `F_o` is negative where the sea gives heat to its neighbors, so `A` is the energy budget of the surface with the heat divergence of the sea, and the sum of `A` over the sea is about the sum of `S_s`. `C_s ΔT / Δt` is the change of the heat of the air and the mixed layer in the step, with `C_s` their heat capacity. A mixed layer that cools gives its heat to `A`, as the storage term `G` of Priestley and Taylor (1972). The bound applies after the transport of the heat of the sea, and it takes the evaporation above the bound out of the humidity of the cell.

The equilibrium evaporation is the rate of a wet surface with little advection of dry air. The model uses it as an upper bound, not as the rate. `A` has no net infrared of the surface, because the open water shares the temperature of its air, so the model has no net infrared between them. `A` has no heat that the column stores or gives up, because the column loses most of its heat to space and to the transport of the air. The bound is thus looser than the equilibrium evaporation of the net radiation, and it does not bound the evaporation of a warming season. On the Earth preset, it bounds few steps of the sea cells. On a tidally locked Earth, it bounds the evaporation of the day side.

The ground of a land cell has the same bound, with `A = S_g`, the light that the ground absorbs in the step, and `ε` at the temperature of the air at the height of the cell. The bound applies twice. In the energy balance of the ground, a latent heat above `L_v` times the bound stays at that value, with no derivative by the temperatures. In the step of the water, the evaporation is at most the same bound, from the temperatures of the energy step. With no bound on the ground, the rain of the air heats the ground, and the ground gives the heat back as evaporation: on a tidally locked Earth at grid 16, the global `L_v P` is then above the light that the surface absorbs.

In the frame of the moist static energy, the latent heat of the evaporation of the sea goes into the air of the same cell. So the bound does not cool the surface. It keeps the air drier than the bulk formula would.

Sources: Manabe (1969), Armour et al. (2019), Green (1970), Stone (1972), Held and Larichev (1996), Lu et al. (2022), Eady (1949), Lindzen and Farrell (1980), DeCosmo et al. (1996), Hartmann (2016), Priestley and Taylor (1972), Allen et al. (1998), Kelliher et al. (1995).

### Precipitation

The rain has three parts: the supply of vapor to the column, a drizzle over land, and the water of the air that saturates. The wind that climbs a slope lifts the air, so the air saturates sooner:

```
P = min(P_c + P_d + P_s, C q_z / Δt)
P_c = max(S, 0) min(r / r_max, 1),   r = q_z / q_s,top
P_d = d (q_z / q_s') q_z C            over land
P_s = E(q_z − RH_P q_s', b) (1 − exp(−Δt / τ_P)) C / Δt
q_z = q exp(−z / H_q)
q_s' = q_s(T_a) exp(−u·∇z_s c_oro τ_P / H_s)
q_s,top = q_s' exp(−(dq_s/dT / q_s) g z_r / c_p)
H_s = q_s / (Γ dq_s/dT)
```

`S` is the supply of vapor to the column in the step before, below. The part `P_c` of the supply falls as rain, and the share grows with the relative humidity `r` up to `r_max = 0.95`, after Willeit et al. (2022). `r` is the relative humidity of the air at the top of a dry-adiabatic lift of `z_r = 300 m`. Over land, the drizzle `P_d` takes the water of the air at the rate `d = 1 / (50 days)` at saturation. It is after the term of the land of Willeit et al. (2022, Appendix A4), whose rate grows with the relative humidity. `r_max`, `z_r`, and `d` are tuned. The ratio `q_z / q_s'` of `P_d` is at most 1.

The supply is the convergence of the transport of the vapor plus a share of the evaporation:

```
S = C_v + ρ_r E
C_v = c_v C (q⁺ − q⁻) / Δt
```

`q⁻` and `q⁺` are the humidity before and after the transport of the step, with the advection and the eddy diffusion. `E` is the evaporation of the cell in the step, not the function `E(x, b)` below. `c_v = 1` is tuned. Two passes of a smoothing between the neighbors then move `0.2 (A_min / A_i) (C_v,j − C_v,i)` from each neighbor `j` to cell `i`, with `A_min` the smaller area of the two cells. Each pass keeps the sum of `A C_v`. The two passes and the weight 0.2 are tuned.

All the evaporation of a cell counts in its supply, `ρ_r = 1`, except on a land cell with `C_v ≤ 0`. Deep convection needs the convergence of the large-scale flow (Kuo 1965). So in a column with no convergence, only the evaporation that falls in the same cell counts, the local recycling ratio of Trenberth (1999), and the rest leaves with the air:

```
ρ_T = E L / (E L + 2 F),   F = C q |u|
ρ_r = s ρ_T + (1 − s)
```

`L` is the width of the cell, the square root of its area, and `F` is the flux of vapor through it. Deep convection is the regime of the weak temperature gradient below, so the cut holds by the share `s` of that regime.

The humidity inside a cell spreads about its mean `q` in a triangular distribution of the half-width `b = γ q_s`, after Smith (1990). `E(x, b)` is the mean of the water above the threshold over the distribution, with `r = x / b`:

```
E = 0                          for r ≤ −1
E = b (1 + r)³ / 6             for −1 < r ≤ 0
E = b (r + (1 − r)³ / 6)       for 0 < r < 1
E = x                          for r ≥ 1
```

So a part of the cell rains while the mean humidity is below `RH_P q_s`, down to `(RH_P − γ) q_s`. Rosch et al. (2015) list the half-widths `γ q_s` of the schemes that scale the spread with `q_s`: `γ` is 0.075 to 0.1 near the ground and 0.15 to 0.3 in the free troposphere. The model takes `γ = 0.15`, the bottom of the range of the free troposphere, from the tuning.

In Smith (1990), the spread is about the saturation `q_s`, so condensation starts at a critical relative humidity `RH_c = 1 − γ`, which is 0.7 to 0.85. The model puts the spread about `RH_P q_s`, so `P_s` starts at a relative humidity of 0.80, inside that range. `RH_P` and `γ` are both tuned.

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

In a cold run of the Earth preset at 32, the share of the land below 10 mm a year is about 21 times the 1.13 % of Beck et al. (2023) on the same cells, so the dry land is too wide. On the tidally locked preset, the rain falls on the day side, and the night side is dry, as in Merlis and Schneider (2010). `τ_P = 2 h` is the time scale of rain. A step of the Earth is about a day, so nearly all the water above `RH_P q_s` falls in one step. `RH_P = 0.95` is tuned. The Earth preset at 32 gives a global mean precipitation of 2.7 mm/day, and GPCP gives 2.7 mm/day (Adler et al. 2018).

A slope lifts the air by `u·∇z_s c_oro τ_P` in the time of the rain, and the saturation falls with the scale height `H_s` of `q_s` along the lapse rate `Γ`, which is about 2.4 km at 288 K. So only humid air rains on a slope, and dry air does not, as in the saturated upstream air of Smith and Barstad (2004). `z_s` is the mean height of the cells. Its gradient is the least-squares gradient of the grid. The air that leaves the slope has lost its water, so a rain shadow forms on the far side. Air that sinks on a lee slope warms along the same lapse rate, so the same formula raises its `q_s`, and the lee rains less. In the linear theory of Smith and Barstad (2004), the descent of the lee is the sink of the condensate.

The precipitation of a step comes from `q` at the start of the step. The rain of a step takes at most the water of the column.

Sources: Willeit et al. (2022), Kuo (1965), Trenberth (1999), Smith (1990), Rosch et al. (2015), Smith and Barstad (2004), Roe (2005), Adler et al. (2018), Sobel and Bretherton (2000), Polvani and Sobel (2002), Matsuno (1966), Gill (1980), Beck et al. (2023).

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

The gyres carry the heat of the mixed layer. A gyre moves the warm water of the whole thermocline, so the transport of heat uses the full transport of the gyre. The geostrophic flow fills the thermocline, so the deep layer below the mixed layer also moves with the gyre, at the speed `F_e / (L_e H_c)`, and carries its own temperature. In the ventilated thermocline, the water below the mixed layer flows with the gyre, and the subtropical cells carry it to the equator (Luyten, Pedlosky, and Stommel 1983; McCreary and Lu 1994).

The Ekman transport also carries heat, with the 2-layer scheme of Codron (2012, Sect. 2.3). Below the mixed layer, a deep layer of `H_d = 350 m` has its own temperature `T_d`. Codron gives 150 to 350 m for this layer, and 350 m is the upper end of that range. The Ekman flow in the mixed layer carries the temperature `T` of its upstream cell. Its return flow in the deep layer runs the other way and carries `T_d` of its upstream cell. The divergence of the Ekman transport of a cell is a vertical flow `W`. Where the transport diverges, deep water rises into the mixed layer with its `T_d`. Where it converges, mixed-layer water sinks into the deep layer with its `T`. A cell under ice gives the water at `T_f`, the freezing point of sea water, and the heat that reaches it melts the ice. After the step, a deep layer that is warmer than the mixed layer mixes with it, the convective adjustment of Codron (2012, Sect. 2.3). Under ice, the heat of a deep layer above `T_f` melts the ice. The step is in flux form. Each edge moves the volume flux times the upwind temperature out of one cell and into the other, and the vertical flow moves the temperature of the layer that it leaves, so the step keeps the heat. A new run starts the deep layer at `(2 T + T_f) / 3`, the temperature of the return flow of the 1.5-layer scheme of Codron (2012, Eq. 4) with `α = 2/3`.

Near the equator, the upwelled water comes from the equatorial thermocline. In the steady zonal balance of the upper layer of the reduced-gravity model of Jin (1997b, Eq. 2.1), the slope of the thermocline balances the zonal stress (Cane and Sarachik 1981). Eq. 2.1 of Jin (1997a) is the integral of this balance along the equator:

```
g' ∂h/∂x = τ_x / (ρ_w H)
g' = c₀² / H
T_up = T_d + w (T − T_d)
w = exp(−y² / 2L_o²) (1 + tanh((H + h − z_e) / δ)) / 2
L_o = sqrt(c₀ / β)
```

`h` is the anomaly of the depth of the thermocline, and `H = 150 m` is its mean depth, the reference depth of Jin (1997b, Sect. 2). `c₀ = 2.9 m/s` is the speed of the first baroclinic Kelvin wave of the ocean. Chelton et al. (1998) give 2.5 to 3 m/s for the speed of the first baroclinic gravity wave near the equator. With the crossing time `L / c₀` of 2 months of Jin (1997b, Sect. 2), it gives a basin width `L` of 15,000 km. `L_o` is the oceanic deformation radius, about 360 km on the Earth. Each month, the model fits `h` to the slope by least squares, over the edges between the sea cells within `3 L_o` of the equator. The fit is a Gauss-Seidel iteration with over-relaxation, from a flat thermocline, to a change of at most 10⁻⁴ of the largest step of `h` along an edge. The anomaly then has a mean of 0 in each connected part of the band, because the tilt moves warm water from the east to the west and keeps its volume (Jin 1997a).

`T_up` is the temperature of the upwelled water. `z_e` is the depth `H_mix` of the mixed layer. Where the thermocline is deep, the water at the base of the mixed layer is warm surface water, so `w` is near 1. Where the thermocline reaches the mixed layer, the water is deep water. The tanh profile of the temperature about the thermocline, with the sharpness `δ = 25 m`, is after Jin (1997a). `δ` is tuned. The weight `exp(−y² / 2L_o²)` has the meridional shape of the equatorial Kelvin wave (Gill 1980), so `T_up` is `T_d` away from the equator. The extra heat of the upwelling, `w (T − T_d)` times its flow, is summed over each connected part of the band and taken back from the upwelling of that part, in proportion to the upwelling. So the warm upwelling moves heat inside the band and keeps the heat of the sea.

The advection is an upwind step, in sub-steps that keep the Courant number at most 1, with at most 128 sub-steps. If the rates of a cell exceed one per sub-step, they shrink, and each edge takes the smaller shrink of its two cells, so the fluxes of an edge stay equal and opposite. Water that flows in from a cell under ice is at the freezing point. Heat that flows into a cell under ice melts the ice from below.

Sources: Ekman (1905), Sverdrup (1947), Stommel (1948), Gill (1968), Gill (1980), Arakawa and Lamb (1977), Large and Pond (1981), Patankar (1980), Godfrey (1989), Pedlosky et al. (1997), Ralph and Niiler (1999), Cane and Sarachik (1981), Jin (1997a), Jin (1997b), Luyten, Pedlosky, and Stommel (1983), McCreary and Lu (1994), Codron (2012), Vallis (2017), Chelton et al. (1998).

### Overturning circulation

The mixed layer and the deep layer of each sea cell have a salinity `S` and `S_d`, in g/kg. A new run starts both at 35 g/kg. The fresh water of the sea changes `S` by a virtual flux of salt with the fixed salinity `S₀ = 35 g/kg` of Rahmstorf (1996, Sect. 2):

```
ΔS = −S₀ (F − F̄) / (ρ_w H_mix)
F = (P − E) Δt + R + ρ_i (h̄_prev − h̄)
```

`F` is the fresh water of a month into a sea cell, in kg/m²: the precipitation minus the evaporation, the runoff of the land cells whose nearest sea cell it is, and the melt of the ice minus its growth, from the change of the monthly mean ice thickness `h̄`, with `ρ_i = 917 kg/m³`. `F̄` is the mean of `F` over the sea, so the salt of the sea stays the same. `H_mix` is the depth of the mixed layer. The flows of the heat of the section above also carry the salt of the two layers each month, in the same flux form, and the eddy diffusivity of the heat mixes the salt of the mixed layer.

The density of the surface water is the simplified equation of state of Roquet et al. (2015, Eq. 17, Table 3), with the linear haline term and the cabbeling term:

```
ρ − ρ₀ = b₀ S − (C_b / 2) (T − θ₀)²
```

`b₀ = 0.77 kg/m³ per g/kg`, `C_b = 0.011 kg/m³/K²`, and `θ₀ = −4.5 °C`. `T` is the monthly mean surface temperature, in °C.

The sinking regions are the connected parts of the sea poleward of 45°, in the sea that joins the equator without a latitude whose circle is all sea and has land on its poleward side. A channel around the planet, as the Drake Passage, stops the sinking of its hemisphere (Toggweiler and Samuels 1995). The far end of the cell of a region is the band from 25° to 35° of the other hemisphere, where the deep water of the Atlantic leaves the basin in the box model of Rahmstorf (1996, Sect. 2). A cell of a region is dense if three conditions hold:

- Its surface water is denser than the mean of the far end.
- Its largest monthly ice cover of the last year is below 0.15. Deep convection needs open water in winter, because the ice stops the loss of heat to the air (Marshall and Schott 1999). The ice-covered Arctic thus does not sink. 0.15 is tuned.
- Its surface water is at most `Δρ_m = 0.8 kg/m³` lighter than the densest open surface water of the regions of its connected sea. Lighter water sinks only to intermediate depths, as the water of the North Pacific does (Warren 1983; Talley 1993). `Δρ_m` is tuned.

Each region sinks by the flow law of Rahmstorf (1996, Eq. 3):

```
m = k (ρ̄_N − ρ_S)
m_i = k (ρ_i − ρ_S) A_i / Σ A
```

`ρ̄_N` is the mean density of the dense cells of the region, and `ρ_S` is the density of the far end. Each dense cell `i` of area `A_i` sinks in proportion to its excess. `k = 14 Sv per kg/m³` is tuned to the overturning of the Atlantic at 26° N of 17 Sv of the RAPID array (McCarthy et al. 2015). The sinking water rises at the same rate per area over its connected sea (Stommel and Arons 1960). The deep layer carries it from the sinking cells to the rising cells as a potential flow, `∇²φ = s`, with `s` the sinking minus the rising, and the mixed layer carries the opposite flow. A conjugate gradient solve gives `φ` each month. These flows join the Ekman flow of the heat and the salt. The model sets the sinking from the monthly mean surface temperature and salinity at the end of each month.

Sources: Rahmstorf (1996), Roquet et al. (2015), Toggweiler and Samuels (1995), Marshall and Schott (1999), Warren (1983), Talley (1993), McCarthy et al. (2015), Stommel and Arons (1960).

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

Over the sea, the low cloud follows the estimated inversion strength (EIS) of Wood and Bretherton (2006), their Eqs. 4 to 6 and Sect. 3:

```
c = max(c, c_low)
c_low = clamp(0.14 + 0.060 EIS, 0, 0.8)
EIS = LTS − Γ_m (z₇₀₀ − z_LCL)
LTS = θ₇₀₀ − θ_s
z₇₀₀ = (R T / g) ln(p_s / 700 hPa)
Γ_m = (g / c_p) [1 − (1 + L_v q_s / (R T_m)) / (1 + L_v² q_s / (c_p R_v T_m²))]
```

`θ_s` is the potential temperature of the surface air, and `θ₇₀₀` is that of the free air at 700 hPa. `Γ_m` is the moist adiabatic lapse rate at 850 hPa and at `T_m`, the mean of `T` and `T₇₀₀`. `z_LCL = 25 m (100 − RH)` is the lifting condensation level of Lawrence (2005), with the relative humidity `RH` of the cell in percent. `z₇₀₀ − z_LCL` is at least 0. The largest low cloud of 0.8 is tuned.

The free air at 700 hPa is on the moist pseudo-adiabat (Wallace and Hobbs 2006, Sect. 3.7) of saturated air with the moist static energy of air at `T₀` and the relative humidity 0.8 (Emanuel, Neelin, and Bretherton 1994). The relative humidity 0.8 is tuned. `T₀ = s T̄ + (1 − s) T_w` blends the mean temperature `T̄` of the weak temperature gradient, from the section "Precipitation", with the warm sector `T_w`. Outside the tropics, moist convection in the warm sector of the eddies sets the stability of the free air (Juckes 2000). `T_w` is the temperature of air at the relative humidity 0.8 with the moist static energy `h + h_w`:

```
h = c_p T + 0.8 L_v q_s(T)
h_w = (1/2) L_h |∂h̄/∂y|
```

`h̄` is the mean of `h` over a band of 2° of latitude, and its gradient is the centered difference over the bands next to it. `h_w` is half the standard deviation of `h`, as a mixing length `L_h` times the gradient of the zonal mean (Frierson, Held, and Zurita-Gotor 2006). `L_h = 2,500 km` is tuned.

Each cell has one kind of cloud. The cloud is convective if `c_conv` is at least `c` and the cell rains. Over the sea, the cloud is the cloud of the inversion if `c_low` is larger than the other cloud. Otherwise, the cloud is the cloud of the humidity.

The clouds change the reflection of the air and the outgoing infrared at each step:

```
R = m(z) R_clear + R_c c
R_c = γ₁ τ_c / (1 + γ₁ τ_c),  γ₁ = 3 (1 − g) / 4
OLR = (1 − f_w(T)) σ T⁴ / (1 + 3(τ + Δτ_c c)/4) + (1 − c) f_w(T) σ T⁴ / (1 + 3τ_w/4) + c f_w(T_c) σ T_c⁴ / (1 + 3τ_w(T_c)/4)
T_c = T − Γ z_c
```

`R_c` is the reflection of a cloud that scatters and does not absorb, from the two-stream approximation of Eddington (Meador and Weaver 1980, Table 1), averaged over the angle of the sun. For a direct beam at the cosine `μ₀` of the zenith angle, Eq. 24 of Meador and Weaver gives `R(μ₀) = [γ₁τ_c + (γ₃ − γ₁μ₀)(1 − e^(−τ_c/μ₀))] / (1 + γ₁τ_c)`, with `γ₃ = (2 − 3gμ₀)/4`. Then `γ₃ − γ₁μ₀ = 1/2 − 3μ₀/4`, and its mean over the sky, weighted by `2μ₀`, is zero. Where `τ_c/μ₀` is large, `e^(−τ_c/μ₀)` is small, so the mean of `R(μ₀)` is `γ₁τ_c / (1 + γ₁τ_c)`. At `τ_c = 3.7`, the numerical mean is 0.2948, against 0.2939. A single beam at `μ₀ = 0.5` gives 0.382. The model uses the mean, because the sun of a step moves across the cell. The optical depth of a cloud is `τ_c = 3.7`, the global mean of ISCCP for July 1983 to June 1994 (Rossow and Schiffer 1999). The asymmetry factor of the droplets is `g = 0.85` (Hartmann 2016). So `R_c = 0.294`. `R_clear = 0.107` is the reflection of clear air at sea level, tuned to the checks of the Earth preset. Clear air reflects in proportion to its mass `m(z)` above the cell, as in the section "Snow, ice, and albedo feedback". The clouds of a cell are above its ground, so their part of `R` does not follow `m(z)`. Tier 1 takes the cloud cover `c_0 = 0.6`, so its `R_0 = R_clear + R_c c_0 = 0.283`.

In the window band, a cloud is black and emits at the temperature `T_c` of its top. Above the top, the ozone and the continuum of the vapor at `T_c` absorb. The tops are `z_c = 4,077 m` above the surface: the global mean temperature of the cloud tops of ISCCP is 261.5 K (Rossow and Schiffer 1999), 26.5 K below the global mean surface air of 288 K, and `Γ` is 6.5 K/km on the Earth. Outside the window band, the clouds add `Δτ_c c` to the optical depth of the gray air. `Δτ_c = 0.22` is tuned to the longwave cloud effect of CERES.

The cloud of the inversion has its top at `z_low = 4,077 m`, the same height as `z_c`. `z_low` is tuned. The top of a convective cloud is the anvil, at the fixed temperature `T_anvil = 220 K` (Hartmann and Larson 2002). If `T_c` is warmer than `T_anvil`, the OLR at the top of the atmosphere takes the anvil top, and the column keeps the OLR of the top at `T_c`. The difference of the two OLRs, times the area of the cell, is the extra heating of the free air by the anvil. The weak temperature gradient spreads the heating of the free troposphere within the equatorial deformation radius (Sobel and Bretherton 2000). So the sum of the heating of each band of 2° goes to the bands near it, in the next step:

```
H_k = Σ_j K_kj Q_j / Σ_k' K_k'j A_k'
```

`Q_j` is the sum of the extra heating of band `j`, `A_k` is the area of band `k`, and `K_kj` is the weight `K` of the section "Precipitation" between the centers of the bands. `H_k`, in W/m², comes off the OLR of the column of each cell of band `k`. The sum of `A_k H_k` is the sum of `Q_j`, so the spread keeps the heating.

The Earth preset at 32 gives these global means at the top of the atmosphere, in W/m², against CERES EBAF Ed4.1 for July 2005 to June 2015, with the clear sky of the whole region (NASA 2021, Tables 2-1 and 4-1):

| Value | Model | CERES |
| --- | --- | --- |
| Clear-sky OLR | 265.0 | 265.9 |
| Clear-sky reflected light | 55.1 | 53.8 |
| Longwave cloud effect | 26.3 | 25.8 |
| Shortwave cloud effect | −47.0 | −45.3 |

The checks print these values.

Sources: Slingo (1987), Wood and Bretherton (2006), Lawrence (2005), Wallace and Hobbs (2006), Emanuel, Neelin, and Bretherton (1994), Juckes (2000), Frierson, Held, and Zurita-Gotor (2006), Hartmann and Larson (2002), Sobel and Bretherton (2000), Donohoe and Battisti (2011), Meador and Weaver (1980), Rossow and Schiffer (1999), Hartmann (2016), NASA (2021).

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
| `H_t` | 1,500 m | The boundary layer `H_bl` of the model. Tuned |
| `D_m` | 0.96 × 10⁶ m²/s | Armour et al. (2019, Sect. 2c). Tuned |
| Bound of the shape `s_q` | 80° of latitude | Tuned |
| Factor of the speed `u_e` | 0.31 | Eady (1949), Lindzen and Farrell (1980) |
| `C_E`, `w_g` | 1.3 × 10⁻³, 5 m/s | Within the spread of DeCosmo et al. (1996), and the gust speed of "Ocean currents" |
| `f_h` | 0.5, 1, 1.5 | The Humidity setting |
| `W_fc`, share of `W_fc` for a wet soil | 150 kg/m², 0.75 | Manabe (1969) |
| `τ_P` | 2 h | Shorter than a step, so the excess falls in one step |
| `RH_P` | 0.95 | Tuned |
| `r_max`, `d` | 0.95, 1 / (50 days) | After Willeit et al. (2022). Tuned |
| `z_r` | 300 m | Tuned |
| `c_v` | 1 | Tuned |
| Smoothing of `C_v` | 2 passes, weight 0.2 | Tuned |
| `γ` | 0.15 | The bottom of the range of the free troposphere in Rosch et al. (2015), after Smith (1990). Tuned with `RH_P` |
| `c_oro` | 1.5 | Tuned. 1 makes the time of the lift the time of the rain `τ_P` |
| `r_s` | 70 s/m | Allen et al. (1998); Kelliher et al. (1995) give about 50 s/m |
| Bounds of the `RH` of the infrared | 0.05, 1 | Numerical limit, and the saturation |
| Band of `T̄` | 2° of latitude | Numerical choice |
| Share `s` of `T̄` | `exp(−y² / 2L²)`, `L = sqrt(c / β)` | Sobel and Bretherton (2000), Polvani and Sobel (2002), Matsuno (1966), Gill (1980) |
| `RH_c0` | 0.25 | Tuned to the cloud cover of ERA5 |
| Change of `RH_c` with `w`, scale of `w` | 0.1, 0.01 m/s | After Slingo (1987) |
| `H_bl` | 1.5 km | Within 200 m to 4 km of Stull (2017), p. 690. Tuned |
| `c_conv` | `0.245 + 0.125 ln P`, at most 0.8 | Slingo (1987) |
| `c_0`, `R_clear` | 0.6, 0.107 | Tuned to the checks of the Earth preset |
| `τ_c`, `z_c`, `g` | 3.7, 4,077 m, 0.85 | Rossow and Schiffer (1999), Hartmann (2016) |
| `Δτ_c` | 0.22 | Tuned to the longwave cloud effect of CERES, NASA (2021) |
| `c_low` | `0.14 + 0.060 EIS` | Wood and Bretherton (2006), Sect. 3 |
| Largest `c_low` | 0.8 | Tuned. The fit of Wood and Bretherton (2006) reaches it at an EIS of 11 K |
| Relative humidity of the free air of the EIS | 0.8 | After Emanuel, Neelin, and Bretherton (1994). Tuned |
| `L_h` | 2,500 km | After Frierson, Held, and Zurita-Gotor (2006). Tuned |
| `z_low` | 4,077 m | The `z_c` of the other clouds. Tuned |
| `T_anvil` | 220 K | Hartmann and Larson (2002) |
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
| `n` | `eddy_exponent` | 2 | 2 to 3 | Tuned. The range holds the value of Lu et al. (2022), 3 |
| `G_0` | `reference_gradient` | 6.3 × 10⁻⁶ K/m | 4 × 10⁻⁶ to 9 × 10⁻⁶ K/m | Tuned |
| `K_o` | `ocean_diffusivity` | 2.6 × 10³ m²/s | 1.3 × 10³ to 5.2 × 10³ m²/s | Tuned |
| The share of the heat of the currents | `current_heat` | 1 | 0.5 to 1 | Tuned. 1 carries all of it |
| `A_0` | `air_absorption` | 0.25 | 0.2 to 0.3 | Tuned |
| `A_max` | `max_ice_fraction` | 0.89 | 0.8 to 0.95 | Tuned |
| `RH` | `relative_humidity` | 0.8 | 0.7 to 0.9 | Tuned |
| `H_q` | `humidity_depth_m` | 2,400 m | 1,500 to 2,500 m | Tuned |
| `H_t` | `transport_depth_m` | 1,500 m | 500 to 3,000 m | Tuned |
| `RH_P` | `rain_humidity` | 0.95 | 0.7 to 1 | Tuned |
| `r_max` | `rain_max_humidity` | 0.95 | 0.8 to 1 | Tuned |
| `z_r` | `rain_lift_m` | 300 m | 0 to 1,000 m | Tuned |
| `α` of the equilibrium evaporation | `priestley_taylor` | 1.26 | 1 to 3 | Tuned |
| `c_v` | `convergence_factor` | 1 | 0.1 to 1.5 | Tuned |
| `d` | `drizzle_rate` | 1 / (50 days) | 0 to 1 / (20 days) | Tuned |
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

Abramowitz, M., & Stegun, I. A. (1964). Handbook of Mathematical Functions with Formulas, Graphs, and Mathematical Tables. National Bureau of Standards.

Adler, R. F., Sapiano, M. R. P., Huffman, G. J., Wang, J.-J., Gu, G., Bolvin, D., Chiu, L., Schneider, U., Becker, A., Nelkin, E., Xie, P., Ferraro, R., & Shin, D.-B. (2018). The Global Precipitation Climatology Project (GPCP) monthly analysis (new version 2.3) and a review of 2017 global precipitation. Atmosphere, 9(4), 138. https://doi.org/10.3390/atmos9040138

Adler, R., Wang, J.-J., Sapiano, M., Huffman, G., Chiu, L., Xie, P.-P., Ferraro, R., Schneider, U., Becker, A., Bolvin, D., Nelkin, E., Gu, G., & NOAA CDR Program. (2017). Global Precipitation Climatology Project (GPCP) Climate Data Record (CDR), Version 2.3 (Monthly). NOAA National Centers for Environmental Information. https://doi.org/10.7289/V56971M6

Allen, R. G., Pereira, L. S., Raes, D., & Smith, M. (1998). Crop evapotranspiration: Guidelines for computing crop water requirements (FAO Irrigation and Drainage Paper 56). Food and Agriculture Organization of the United Nations. https://www.fao.org/3/X0490E/x0490e00.htm

Amestoy, P. R., Davis, T. A., & Duff, I. S. (1996). An approximate minimum degree ordering algorithm. SIAM Journal on Matrix Analysis and Applications, 17(4), 886–905. https://doi.org/10.1137/S0895479894278952

Arakawa, A., & Lamb, V. R. (1977). Computational design of the basic dynamical processes of the UCLA general circulation model. Methods in Computational Physics, 17, 173–265. https://doi.org/10.1016/B978-0-12-460817-7.50009-4

Armour, K. C., Siler, N., Donohoe, A., & Roe, G. H. (2019). Meridional atmospheric heat transport constrained by energetics and mediated by large-scale diffusion. Journal of Climate, 32(12), 3655–3680. https://doi.org/10.1175/JCLI-D-18-0563.1. The model uses the revised manuscript of January 2019: https://eartharxiv.org/repository/object/1237/download/2843/

Back, L. E., & Bretherton, C. S. (2009). On the relationship between SST gradients, boundary layer winds, and convergence over the tropical oceans. Journal of Climate, 22(15), 4182–4196. https://doi.org/10.1175/2009JCLI2392.1

Barth, T. J., & Jespersen, D. C. (1989). The design and application of upwind schemes on unstructured meshes. AIAA Paper 89-0366. https://doi.org/10.2514/6.1989-366

Beck, H. E., McVicar, T. R., Vergopolan, N., Berg, A., Lutsko, N. J., Dufour, A., Zeng, Z., Jiang, X., van Dijk, A. I. J. M., & Miralles, D. G. (2023). High-resolution (1 km) Köppen-Geiger maps for 1901–2099 based on constrained CMIP6 projections. Scientific Data, 10, 724. https://doi.org/10.1038/s41597-023-02549-6

Berger, A. L. (1978). Long-term variations of daily insolation and Quaternary climatic changes. Journal of the Atmospheric Sciences, 35(12), 2362–2367. https://doi.org/10.1175/1520-0469(1978)035<2362:ltvodi>2.0.co;2

Bolton, D. (1980). The computation of equivalent potential temperature. Monthly Weather Review, 108(7), 1046–1053. https://doi.org/10.1175/1520-0493(1980)108<1046:tcoept>2.0.co;2

Braithwaite, R. J. (1995). Positive degree-day factors for ablation on the Greenland ice sheet studied by energy-balance modelling. Journal of Glaciology, 41(137), 153–160. https://doi.org/10.3189/S0022143000017846

Briegleb, B. P., Bitz, C. M., Hunke, E. C., Lipscomb, W. H., Holland, M. M., Schramm, J. L., & Moritz, R. E. (2004). Scientific description of the sea ice component in the Community Climate System Model, Version 3 (NCAR Technical Note NCAR/TN-463+STR). National Center for Atmospheric Research. https://doi.org/10.5065/D6HH6H1P

Briggs, W. L., Henson, V. E., & McCormick, S. F. (2000). A Multigrid Tutorial (2nd ed.). SIAM. https://doi.org/10.1137/1.9780898719505

Brunette, C., Tremblay, L. B., & Newton, R. (2022). A new state-dependent parameterization for the free drift of sea ice. The Cryosphere, 16(2), 533–557. https://doi.org/10.5194/tc-16-533-2022

Budyko, M. I. (1969). The effect of solar radiation variations on the climate of the Earth. Tellus, 21(5), 611–619. https://doi.org/10.1111/j.2153-3490.1969.tb00466.x

Calov, R., & Greve, R. (2005). A semi-analytical solution for the positive degree-day model with stochastic temperature variations. Journal of Glaciology, 51(172), 173–175. https://doi.org/10.3189/172756505781829601

Cane, M. A., & Sarachik, E. S. (1981). The response of a linear baroclinic equatorial ocean to periodic forcing. Journal of Marine Research, 39(4), 651–693.

Chelton, D. B., deSzoeke, R. A., Schlax, M. G., El Naggar, K., & Siwertz, N. (1998). Geographical variability of the first baroclinic Rossby radius of deformation. Journal of Physical Oceanography, 28(3), 433–460. https://doi.org/10.1175/1520-0485(1998)028<0433:GVOTFB>2.0.CO;2

Copernicus Climate Change Service. (2019). ERA5 monthly averaged data on single levels from 1940 to present. Copernicus Climate Change Service (C3S) Climate Data Store (CDS). https://doi.org/10.24381/cds.f17050d7

Codron, F. (2012). Ekman heat transport for slab oceans. Climate Dynamics, 38(1–2), 379–389. https://doi.org/10.1007/s00382-011-1031-3

Cormier, J. G., Hodges, J. T., & Drummond, J. R. (2005). Infrared water vapor continuum absorption at atmospheric temperatures. The Journal of Chemical Physics, 122(11). https://doi.org/10.1063/1.1862623

Cuesta, J., Edouart, D., Mimouni, M., Flamant, P. H., Loth, C., Gibert, F., Marnas, F., Bouklila, A., Kharef, M., Ouchène, B., Kadi, M., & Flamant, C. (2008). Multiplatform observations of the seasonal evolution of the Saharan atmospheric boundary layer in Tamanrasset, Algeria, in the framework of the African Monsoon Multidisciplinary Analysis field campaign conducted in 2005. Journal of Geophysical Research: Atmospheres, 113. https://doi.org/10.1029/2007JD009417

Davis, T. A. (2006). Direct Methods for Sparse Linear Systems. SIAM. https://doi.org/10.1137/1.9780898718881

DeCosmo, J., Katsaros, K. B., Smith, S. D., Anderson, R. J., Oost, W. A., Bumke, K., & Chadwick, H. (1996). Air-sea exchange of water vapor and sensible heat: The Humidity Exchange Over the Sea (HEXOS) results. Journal of Geophysical Research: Oceans, 101(C5), 12001–12016. https://doi.org/10.1029/95JC03796

Dickinson, R. E., Henderson-Sellers, A., & Kennedy, P. J. (1993). Biosphere-Atmosphere Transfer Scheme (BATS) Version 1e as coupled to the NCAR Community Climate Model (NCAR Technical Note NCAR/TN-387+STR). https://doi.org/10.5065/D67W6959

Donohoe, A., & Battisti, D. S. (2011). Atmospheric and surface contributions to planetary albedo. Journal of Climate, 24(16), 4402–4418. https://doi.org/10.1175/2011JCLI3946.1. The model uses the revised manuscript of 12 November 2010: https://atmos.uw.edu/~david/Donohoe_Battisti_Albedo.pdf

Eady, E. T. (1949). Long waves and cyclone waves. Tellus, 1(3), 33–52. https://doi.org/10.1111/j.2153-3490.1949.tb01265.x

ECMWF. (2021). IFS Documentation CY47R3 – Part IV: Physical processes. European Centre for Medium-Range Weather Forecasts. https://doi.org/10.21957/eyrpir4vj

Ekman, V. W. (1905). On the influence of the earth's rotation on ocean-currents. Arkiv för Matematik, Astronomi och Fysik, 2(11), 1–52.

Emanuel, K. A., Neelin, J. D., & Bretherton, C. S. (1994). On large-scale circulations in convecting atmospheres. Quarterly Journal of the Royal Meteorological Society, 120(519), 1111–1143. https://doi.org/10.1002/qj.49712051902

Essery, R. (2006). Snow modelling. In ECMWF Seminar on Polar Meteorology, 4–8 September 2006 (pp. 129–142). European Centre for Medium-Range Weather Forecasts.

Elipot, S., Lumpkin, R., Perez, R. C., Lilly, J. M., Early, J. J., & Sykulski, A. M. (2016). A global surface drifter data set at hourly resolution. Journal of Geophysical Research: Oceans, 121(5), 2937–2966. https://doi.org/10.1002/2016JC011716

Elipot, S., Sykulski, A., Lumpkin, R., Centurioni, L., & Pazos, M. (2022). Hourly location, current velocity, and temperature collected from Global Drifter Program drifters world-wide, version 2.01. NOAA National Centers for Environmental Information. https://doi.org/10.25921/x46c-3620

European Centre for Medium-Range Weather Forecasts. (2019). ERA5 Reanalysis (Monthly Mean 0.25 Degree Latitude-Longitude Grid). NSF National Center for Atmospheric Research. https://doi.org/10.5065/P8GT-0R61

Ferziger, J. H., & Perić, M. (2002). Computational Methods for Fluid Dynamics (3rd ed.). Springer.

Flato, G. M., & Hibler, W. D. (1992). Modeling pack ice as a cavitating fluid. Journal of Physical Oceanography, 22(6), 626–651. https://doi.org/10.1175/1520-0485(1992)022<0626:MPIAAC>2.0.CO;2

Forgan, D. (2014). Assessing circumbinary habitable zones using latitudinal energy balance modelling. Monthly Notices of the Royal Astronomical Society, 437(2), 1352–1361. https://doi.org/10.1093/mnras/stt1964

Frierson, D. M. W., Held, I. M., & Zurita-Gotor, P. (2006). A gray-radiation aquaplanet moist GCM. Part I: Static stability and eddy scale. Journal of the Atmospheric Sciences, 63(10), 2548–2566. https://doi.org/10.1175/jas3753.1

Frierson, D. M. W., Held, I. M., & Zurita-Gotor, P. (2007). A gray-radiation aquaplanet moist GCM. Part II: Energy transports in altered climates. Journal of the Atmospheric Sciences, 64(5), 1680–1693. https://doi.org/10.1175/jas3913.1

Frierson, D. M. W., Lu, J., & Chen, G. (2007). Width of the Hadley cell in simple and comprehensive general circulation models. Geophysical Research Letters, 34(18), L18804. https://doi.org/10.1029/2007gl031115

Gamo, M. (1996). Thickness of the dry convection and large-scale subsidence above deserts. Boundary-Layer Meteorology, 79(3), 265–278. https://doi.org/10.1007/BF00119441

Garratt, J. R. (1977). Review of drag coefficients over oceans and continents. Monthly Weather Review, 105(7), 915–929. https://doi.org/10.1175/1520-0493(1977)105<0915:RODCOO>2.0.CO;2

Garratt, J. R. (1992). The atmospheric boundary layer. Cambridge University Press.

Geleyn, J.-F. (1988). Interpolation of wind, temperature and humidity values from model levels to the height of measurement. Tellus A, 40(4), 347–351. https://doi.org/10.1111/j.1600-0870.1988.tb00352.x

Gent, P. R., & McWilliams, J. C. (1990). Isopycnal mixing in ocean circulation models. Journal of Physical Oceanography, 20(1), 150–155. https://doi.org/10.1175/1520-0485(1990)020<0150:IMIOCM>2.0.CO;2

George, A. (1973). Nested dissection of a regular finite element mesh. SIAM Journal on Numerical Analysis, 10(2), 345–363. https://doi.org/10.1137/0710032

Gill, A. E. (1968). A linear model of the Antarctic Circumpolar Current. Journal of Fluid Mechanics, 32(3), 465–488. https://doi.org/10.1017/S0022112068000868

Gill, A. E. (1980). Some simple solutions for heat-induced tropical circulation. Quarterly Journal of the Royal Meteorological Society, 106(449), 447–462. https://doi.org/10.1002/qj.49710644905

Godfrey, J. S. (1989). A Sverdrup model of the depth-integrated flow for the world ocean allowing for island circulations. Geophysical and Astrophysical Fluid Dynamics, 45(1–2), 89–112. https://doi.org/10.1080/03091928908208894

Golub, G. H., & Van Loan, C. F. (2013). Matrix Computations (4th ed.). Johns Hopkins University Press.

Green, J. S. A. (1970). Transfer properties of the large-scale eddies and the general circulation of the atmosphere. Quarterly Journal of the Royal Meteorological Society, 96(408), 157–185. https://doi.org/10.1002/qj.49709640802

Hartmann, D. L. (2016). Global Physical Climatology (2nd ed.). Elsevier.

Hartmann, D. L., & Larson, K. (2002). An important constraint on tropical cloud–climate feedback. Geophysical Research Letters, 29(20), 1951. https://doi.org/10.1029/2002GL015835

Held, I. M. (1975). Momentum transport by quasi-geostrophic eddies. Journal of the Atmospheric Sciences, 32(7), 1494–1497. https://doi.org/10.1175/1520-0469(1975)032<1494:MTBQGE>2.0.CO;2

Held, I. M. (1983). Stationary and quasi-stationary eddies in the extratropical troposphere: Theory. In B. J. Hoskins & R. P. Pearce (Eds.), Large-Scale Dynamical Processes in the Atmosphere (pp. 127–168). Academic Press.

Held, I. M. (2000). The general circulation of the atmosphere. In Proceedings of the 2000 Program in Geophysical Fluid Dynamics. Woods Hole Oceanographic Institution.

Held, I. M., & Larichev, V. D. (1996). A scaling theory for horizontally homogeneous, baroclinically unstable flow on a beta plane. Journal of the Atmospheric Sciences, 53(7), 946–952. https://doi.org/10.1175/1520-0469(1996)053<0946:ASTFHH>2.0.CO;2

Held, I. M., & Suarez, M. J. (1994). A proposal for the intercomparison of the dynamical cores of atmospheric general circulation models. Bulletin of the American Meteorological Society, 75(10), 1825–1830. https://doi.org/10.1175/1520-0477(1994)075<1825:APFTIO>2.0.CO;2

Hersbach, H., Bell, B., Berrisford, P., Hirahara, S., Horányi, A., Muñoz-Sabater, J., Nicolas, J., Peubey, C., Radu, R., Schepers, D., Simmons, A., Soci, C., Abdalla, S., Abellan, X., Balsamo, G., Bechtold, P., Biavati, G., Bidlot, J., Bonavita, M., … Thépaut, J.-N. (2020). The ERA5 global reanalysis. Quarterly Journal of the Royal Meteorological Society, 146(730), 1999–2049. https://doi.org/10.1002/qj.3803

Hibler, W. D. (1979). A dynamic thermodynamic sea ice model. Journal of Physical Oceanography, 9(4), 815–846. https://doi.org/10.1175/1520-0485(1979)009<0815:ADTSIM>2.0.CO;2

Hibler, W. D., & Ackley, S. F. (1982). On modeling the Weddell Sea pack ice. Annals of Glaciology, 3, 125–130. https://doi.org/10.3189/S0260305500002640

Hock, R. (2003). Temperature index melt modelling in mountain areas. Journal of Hydrology, 282(1–4), 104–115. https://doi.org/10.1016/S0022-1694(03)00257-9

Holton, J. R., & Hakim, G. J. (2013). An Introduction to Dynamic Meteorology (5th ed.). Academic Press.

Hunke, E. C., & Lipscomb, W. H. (2010). CICE: the Los Alamos sea ice model documentation and software user's manual, version 4.1 (LA-CC-06-012). Los Alamos National Laboratory.

Hwang, Y.-T., & Frierson, D. M. W. (2010). Increasing atmospheric poleward energy transport with global warming. Geophysical Research Letters, 37(24), L24807. https://doi.org/10.1029/2010gl045440

Jasak, H. (1996). Error analysis and estimation for the finite volume method with applications to fluid flows (PhD thesis). Imperial College London.

Jennings, K. S., Winchell, T. S., Livneh, B., & Molotch, N. P. (2018). Spatial variation of the rain–snow temperature threshold across the Northern Hemisphere. Nature Communications, 9, 1148. https://doi.org/10.1038/s41467-018-03629-7

Jin, F.-F. (1997a). An equatorial ocean recharge paradigm for ENSO. Part I: Conceptual model. Journal of the Atmospheric Sciences, 54(7), 811–829. https://doi.org/10.1175/1520-0469(1997)054<0811:AEORPF>2.0.CO;2

Jin, F.-F. (1997b). An equatorial ocean recharge paradigm for ENSO. Part II: A stripped-down coupled model. Journal of the Atmospheric Sciences, 54(7), 830–847. https://doi.org/10.1175/1520-0469(1997)054<0830:AEORPF>2.0.CO;2

Jolly, W. M., Nemani, R., & Running, S. W. (2005). A generalized, bioclimatic index to predict foliar phenology in response to climate. Global Change Biology, 11(4), 619–632. https://doi.org/10.1111/j.1365-2486.2005.00930.x

Joshi, M. M., & Haberle, R. M. (2012). Suppression of the water ice and snow albedo feedback on planets orbiting red dwarf stars and the subsequent widening of the habitable zone. Astrobiology, 12(1), 3–8. https://doi.org/10.1089/ast.2011.0668

Juckes, M. N. (2000). The static stability of the midlatitude troposphere: The relevance of moisture. Journal of the Atmospheric Sciences, 57(18), 3050–3057. https://doi.org/10.1175/1520-0469(2000)057<3050:TSSOTM>2.0.CO;2

Karger, D. N., Conrad, O., Böhner, J., Kawohl, T., Kreft, H., Soria-Auza, R. W., Zimmermann, N. E., Linder, H. P., & Kessler, M. (2017). Climatologies at high resolution for the earth's land surface areas. Scientific Data, 4, 170122. https://doi.org/10.1038/sdata.2017.122

Kelliher, F. M., Leuning, R., Raupach, M. R., & Schulze, E.-D. (1995). Maximum conductances for evaporation from global vegetation types. Agricultural and Forest Meteorology, 73(1–2), 1–16. https://doi.org/10.1016/0168-1923(94)02178-M

Kiehl, J. T., & Trenberth, K. E. (1997). Earth's annual global mean energy budget. Bulletin of the American Meteorological Society, 78(2), 197–208. https://doi.org/10.1175/1520-0477(1997)078<0197:EAGMEB>2.0.CO;2

Kopparapu, R. K., Ramirez, R., Kasting, J. F., Eymet, V., Robinson, T. D., Mahadevan, S., Terrien, R. C., Domagal-Goldman, S., Meadows, V., & Deshpande, R. (2013). Habitable zones around main-sequence stars: New estimates. The Astrophysical Journal, 765(2), 131. https://doi.org/10.1088/0004-637x/765/2/131

Kopparapu, R. K., Ramirez, R. M., SchottelKotte, J., Kasting, J. F., Domagal-Goldman, S., & Eymet, V. (2014). Habitable zones around main-sequence stars: Dependence on planetary mass. The Astrophysical Journal Letters, 787(2), L29. https://doi.org/10.1088/2041-8205/787/2/l29

Kuo, H. L. (1965). On formation and intensification of tropical cyclones through latent heat release by cumulus convection. Journal of the Atmospheric Sciences, 22(1), 40–63. https://doi.org/10.1175/1520-0469(1965)022<0040:OFAIOT>2.0.CO;2

Large, W. G., & Pond, S. (1981). Open ocean momentum flux measurements in moderate to strong winds. Journal of Physical Oceanography, 11(3), 324–336. https://doi.org/10.1175/1520-0485(1981)011<0324:OOMFMI>2.0.CO;2

Lawrence, M. G. (2005). The relationship between relative humidity and the dewpoint temperature in moist air: A simple conversion and applications. Bulletin of the American Meteorological Society, 86(2), 225–234. https://doi.org/10.1175/BAMS-86-2-225

Lindzen, R. S., & Farrell, B. (1980). A simple approximate result for the maximum growth rate of baroclinic instabilities. Journal of the Atmospheric Sciences, 37(7), 1648–1654. https://doi.org/10.1175/1520-0469(1980)037<1648:ASARFT>2.0.CO;2

Lindzen, R. S., & Nigam, S. (1987). On the role of sea surface temperature gradients in forcing low-level winds and convergence in the tropics. Journal of the Atmospheric Sciences, 44(17), 2418–2436. https://doi.org/10.1175/1520-0469(1987)044<2418:otross>2.0.co;2

Lu, J., Zhou, W., Kong, H., Leung, L. R., Harrop, B., & Song, F. (2022). On the diffusivity of moist static energy and implications for the polar amplification response to climate warming. Journal of Climate, 35(21), 3527–3546. https://doi.org/10.1175/JCLI-D-21-0721.1

Luyten, J. R., Pedlosky, J., & Stommel, H. (1983). The ventilated thermocline. Journal of Physical Oceanography, 13(2), 292–309. https://doi.org/10.1175/1520-0485(1983)013<0292:TVT>2.0.CO;2

Manabe, S. (1969). Climate and the ocean circulation: I. The atmospheric circulation and the hydrology of the earth's surface. Monthly Weather Review, 97(11), 739–774. https://doi.org/10.1175/1520-0493(1969)097<0739:catoc>2.3.co;2

Marshall, J., & Schott, F. (1999). Open-ocean convection: Observations, theory, and models. Reviews of Geophysics, 37(1), 1–64. https://doi.org/10.1029/98RG02739

Matsuno, T. (1966). Quasi-geostrophic motions in the equatorial area. Journal of the Meteorological Society of Japan, 44(1), 25–43. https://doi.org/10.2151/jmsj1965.44.1_25

McCarthy, G. D., Smeed, D. A., Johns, W. E., Frajka-Williams, E., Moat, B. I., Rayner, D., Baringer, M. O., Meinen, C. S., Collins, J., & Bryden, H. L. (2015). Measuring the Atlantic meridional overturning circulation at 26°N. Progress in Oceanography, 130, 91–111. https://doi.org/10.1016/j.pocean.2014.10.006

McCreary, J. P., & Lu, P. (1994). Interaction between the subtropical and equatorial ocean circulations: The subtropical cell. Journal of Physical Oceanography, 24(2), 466–497. https://doi.org/10.1175/1520-0485(1994)024<0466:IBTSAE>2.0.CO;2

McGrath-Spangler, E. L., & Denning, A. S. (2013). Global seasonal variations of midday planetary boundary layer depth from CALIPSO space-borne LIDAR. Journal of Geophysical Research: Atmospheres, 118(3), 1226–1233. https://doi.org/10.1002/jgrd.50198

Meador, W. E., & Weaver, W. R. (1980). Two-stream approximations to radiative transfer in planetary atmospheres: A unified description of existing methods and a new improvement. Journal of the Atmospheric Sciences, 37(3), 630–643. https://doi.org/10.1175/1520-0469(1980)037<0630:TSATRT>2.0.CO;2

Monsi, M., & Saeki, T. (1953). Über den Lichtfaktor in den Pflanzengesellschaften und seine Bedeutung für die Stoffproduktion. Japanese Journal of Botany, 14, 22–52.

Murray, C. D., & Dermott, S. F. (1999). Solar System Dynamics. Cambridge University Press. https://doi.org/10.1017/cbo9781139174817

Myhre, G., Highwood, E. J., Shine, K. P., & Stordal, F. (1998). New estimates of radiative forcing due to well mixed greenhouse gases. Geophysical Research Letters, 25(14), 2715–2718. https://doi.org/10.1029/98gl01908

Nansen, F. (1902). Oceanography of the North Polar Basin. The Norwegian North Polar Expedition 1893–1896: Scientific Results, 3(9). Longmans, Green and Co.

NASA (2021). CERES_EBAF_Ed4.1 data quality summary, version 3. NASA Langley Research Center. https://ceres.larc.nasa.gov/documents/DQ_summaries/CERES_EBAF_Ed4.1_DQS.pdf

NOAA National Centers for Environmental Information. (2022). ETOPO 2022 15 Arc-Second Global Relief Model. NOAA National Centers for Environmental Information. https://doi.org/10.25921/fd45-gt74

North, G. R. (1975). Theory of energy-balance climate models. Journal of the Atmospheric Sciences, 32(11), 2033–2043. https://doi.org/10.1175/1520-0469(1975)032<2033:toebcm>2.0.co;2

North, G. R., Cahalan, R. F., & Coakley, J. A. (1981). Energy balance climate models. Reviews of Geophysics and Space Physics, 19(1), 91–121. https://doi.org/10.1029/rg019i001p00091

Patankar, S. V. (1980). Numerical Heat Transfer and Fluid Flow. Hemisphere Publishing.

Pedlosky, J., Pratt, L. J., Spall, M. A., & Helfrich, K. R. (1997). Circulation around islands and ridges. Journal of Marine Research, 55(6), 1199–1251.

Peel, M. C., Finlayson, B. L., & McMahon, T. A. (2007). Updated world map of the Köppen-Geiger climate classification. Hydrology and Earth System Sciences, 11(5), 1633–1644. https://doi.org/10.5194/hess-11-1633-2007

Pierrehumbert, R. T. (2010). Principles of Planetary Climate. Cambridge University Press. https://doi.org/10.1017/cbo9780511780783

Polvani, L. M., & Sobel, A. H. (2002). The Hadley circulation and the weak temperature gradient approximation. Journal of the Atmospheric Sciences, 59(10), 1744–1752. https://doi.org/10.1175/1520-0469(2002)059<1744:THCATW>2.0.CO;2

Popp, M., & Eggl, S. (2017). Climate variations on Earth-like circumbinary planets. Nature Communications, 8, 14957. https://doi.org/10.1038/ncomms14957

Priestley, C. H. B., & Taylor, R. J. (1972). On the assessment of surface heat flux and evaporation using large-scale parameters. Monthly Weather Review, 100(2), 81–92. https://doi.org/10.1175/1520-0493(1972)100<0081:OTAOSH>2.3.CO;2

Rabatel, A., et al. (2013). Current state of glaciers in the tropical Andes: a multi-century perspective on glacier evolution and climate change. The Cryosphere, 7, 81–102. https://doi.org/10.5194/tc-7-81-2013

Rahmstorf, S. (1996). On the freshwater forcing and transport of the Atlantic thermohaline circulation. Climate Dynamics, 12(12), 799–811. https://doi.org/10.1007/s003820050144

Ralph, E. A., & Niiler, P. P. (1999). Wind-driven currents in the tropical Pacific. Journal of Physical Oceanography, 29(9), 2121–2129.

Roach, C. J., Balwada, D., & Speer, K. (2018). Global observations of horizontal mixing from Argo float and surface drifter trajectories. Journal of Geophysical Research: Oceans, 123(7), 4560–4575. https://doi.org/10.1029/2018JC013750

Roquet, F., Madec, G., Brodeau, L., & Nycander, J. (2015). Defining a simplified yet "realistic" equation of state for seawater. Journal of Physical Oceanography, 45(10), 2564–2579. https://doi.org/10.1175/JPO-D-15-0080.1

Räisänen, P., et al. (2014). Evaluation of North Eurasian snow-off dates in the ECHAM5.4 atmospheric general circulation model. Geoscientific Model Development, 7, 3037–3057. https://doi.org/10.5194/gmd-7-3037-2014

Rančić, M., Purser, R. J., & Mesinger, F. (1996). A global shallow-water model using an expanded spherical cube: Gnomonic versus conformal coordinates. Quarterly Journal of the Royal Meteorological Society, 122(532), 959–982. https://doi.org/10.1002/qj.49712253209

Reeh, N. (1991). Parameterization of melt rate and surface temperature on the Greenland ice sheet. Polarforschung, 59(3), 113–128. https://doi.org/10.2312/polarforschung.59.3.113

Robinson, T. D., & Catling, D. C. (2012). An analytic radiative-convective model for planetary atmospheres. The Astrophysical Journal, 757(1), 104. https://doi.org/10.1088/0004-637X/757/1/104

Roe, G. H. (2005). Orographic precipitation. Annual Review of Earth and Planetary Sciences, 33, 645–671. https://doi.org/10.1146/annurev.earth.33.092203.122541

Roesch, A., Wild, M., Gilgen, H., & Ohmura, A. (2001). A new snow cover fraction parametrization for the ECHAM4 GCM. Climate Dynamics, 17(12), 933–946. https://doi.org/10.1007/s003820100153

Röske, C., Birk, M., & Wagner, G. (2025). Water vapor self-continuum measurements in the infrared atmospheric window and ν2 band region (700–2000 cm⁻¹). Journal of Quantitative Spectroscopy and Radiative Transfer, 347, 109602. https://doi.org/10.1016/j.jqsrt.2025.109602

Ronchi, C., Iacono, R., & Paolucci, P. S. (1996). The "cubed sphere": A new method for the solution of partial differential equations in spherical geometry. Journal of Computational Physics, 124(1), 93–114. https://doi.org/10.1006/jcph.1996.0047

Rossow, W. B., & Schiffer, R. A. (1999). Advances in understanding clouds from ISCCP. Bulletin of the American Meteorological Society, 80(11), 2261–2287. https://doi.org/10.1175/1520-0477(1999)080<2261:AIUCFI>2.0.CO;2

Rosch, J., Heus, T., Brueck, M., Salzmann, M., Mülmenstädt, J., Schlemmer, L., & Quaas, J. (2015). Analysis of diagnostic climate model cloud parameterisations using large-eddy simulations. Quarterly Journal of the Royal Meteorological Society, 141(691), 2199–2205. https://doi.org/10.1002/qj.2515

Saad, Y. (2003). Iterative Methods for Sparse Linear Systems (2nd ed.). SIAM. https://doi.org/10.1137/1.9780898718003

Saad, Y., & Schultz, M. H. (1986). GMRES: A generalized minimal residual algorithm for solving nonsymmetric linear systems. SIAM Journal on Scientific and Statistical Computing, 7(3), 856–869. https://doi.org/10.1137/0907058

Shu, C.-W., & Osher, S. (1988). Efficient implementation of essentially non-oscillatory shock-capturing schemes. Journal of Computational Physics, 77(2), 439–471. https://doi.org/10.1016/0021-9991(88)90177-5

Slingo, J. M. (1987). The development and verification of a cloud prediction scheme for the ECMWF model. Quarterly Journal of the Royal Meteorological Society, 113(477), 899–927. https://doi.org/10.1002/qj.49711347710

Stommel, H., & Arons, A. B. (1960). On the abyssal circulation of the world ocean—I. Stationary planetary flow patterns on a sphere. Deep-Sea Research, 6, 140–154. https://doi.org/10.1016/0146-6313(59)90065-6

Stone, P. H. (1972). A simplified radiative-dynamical model for the static stability of rotating atmospheres. Journal of the Atmospheric Sciences, 29(3), 405–418. https://doi.org/10.1175/1520-0469(1972)029<0405:ASRDMF>2.0.CO;2

Stull, R. B. (1988). An Introduction to Boundary Layer Meteorology. Kluwer Academic Publishers. https://doi.org/10.1007/978-94-009-3027-8

Stull, R. (2011). Wet-bulb temperature from relative humidity and air temperature. Journal of Applied Meteorology and Climatology, 50(11), 2267–2269. https://doi.org/10.1175/JAMC-D-11-0143.1

Séférian, R., Baek, S., Boucher, O., Dufresne, J.-L., Decharme, B., Saint-Martin, D., & Roehrig, R. (2018). An interactive ocean surface albedo scheme (OSAv1.0): formulation and evaluation in ARPEGE-Climat (V6.1) and LMDZ (V5A). Geoscientific Model Development, 11(1), 321–338. https://doi.org/10.5194/gmd-11-321-2018

Sellers, W. D. (1969). A global climatic model based on the energy balance of the earth-atmosphere system. Journal of Applied Meteorology, 8(3), 392–400. https://doi.org/10.1175/1520-0450(1969)008<0392:agcmbo>2.0.co;2

Serreze, M. C., Barrett, A. P., Slater, A. G., Steele, M., Zhang, J., & Trenberth, K. E. (2007). The large-scale energy budget of the Arctic. Journal of Geophysical Research: Atmospheres, 112, D11122. https://doi.org/10.1029/2006JD008230

Shields, A. L., Meadows, V. S., Bitz, C. M., Pierrehumbert, R. T., Joshi, M. M., & Robinson, T. D. (2013). The effect of host star spectral energy distribution and ice-albedo feedback on the climate of extrasolar planets. Astrobiology, 13(8), 715–739. https://doi.org/10.1089/ast.2012.0961

Slingo, J. M. (1987). The development and verification of a cloud prediction scheme for the ECMWF model. Quarterly Journal of the Royal Meteorological Society, 113(477), 899–927. https://doi.org/10.1002/qj.49711347710

Smith, R. N. B. (1990). A scheme for predicting layer clouds and their water content in a general circulation model. Quarterly Journal of the Royal Meteorological Society, 116(492), 435–460. https://doi.org/10.1002/qj.49711649210

Smith, R. B., & Barstad, I. (2004). A linear theory of orographic precipitation. Journal of the Atmospheric Sciences, 61(12), 1377–1391. https://doi.org/10.1175/1520-0469(2004)061<1377:altoop>2.0.co;2

Sobel, A. H., & Bretherton, C. S. (2000). Modeling tropical precipitation in a single column. Journal of Climate, 13(24), 4378–4392. https://doi.org/10.1175/1520-0442(2000)013<4378:MTPIAS>2.0.CO;2

Spiegel, D. S., Menou, K., & Scharf, C. A. (2008). Habitable climates. The Astrophysical Journal, 681(2), 1609–1623. https://doi.org/10.1086/588089

Stevens, B., Duan, J., McWilliams, J. C., Münnich, M., & Neelin, J. D. (2002). Entrainment, Rayleigh friction, and boundary layer winds over the tropical Pacific. Journal of Climate, 15(1), 30–44. https://doi.org/10.1175/1520-0442(2002)015<0030:ERFABL>2.0.CO;2

Stommel, H. (1948). The westward intensification of wind-driven ocean currents. Transactions, American Geophysical Union, 29(2), 202–206. https://doi.org/10.1029/tr029i002p00202

Stull, R. (2017). Practical Meteorology: An Algebra-based Survey of Atmospheric Science (v1.02). University of British Columbia. https://www.eoas.ubc.ca/books/Practical_Meteorology/

Sverdrup, H. U. (1947). Wind-driven currents in a baroclinic ocean; with application to the equatorial currents of the eastern Pacific. Proceedings of the National Academy of Sciences, 33(11), 318–326. https://doi.org/10.1073/pnas.33.11.318

Talley, L. D. (1993). Distribution and formation of North Pacific Intermediate Water. Journal of Physical Oceanography, 23(3), 517–537. https://doi.org/10.1175/1520-0485(1993)023<0517:DAFONP>2.0.CO;2

Thorndike, A. S., Rothrock, D. A., Maykut, G. A., & Colony, R. (1975). The thickness distribution of sea ice. Journal of Geophysical Research, 80(33), 4501–4513. https://doi.org/10.1029/JC080i033p04501

Thornthwaite, C. W. (1948). An approach toward a rational classification of climate. Geographical Review, 38(1), 55–94. https://doi.org/10.2307/210739

Tobler, W. R. (1979). Smooth pycnophylactic interpolation for geographical regions. Journal of the American Statistical Association, 74(367), 519–530. https://doi.org/10.1080/01621459.1979.10481647

Toggweiler, J. R., & Samuels, B. (1995). Effect of Drake Passage on the global thermohaline circulation. Deep-Sea Research Part I, 42(4), 477–500. https://doi.org/10.1016/0967-0637(95)00012-U

Trenberth, K. E. (1999). Atmospheric moisture recycling: Role of advection and local evaporation. Journal of Climate, 12(5), 1368–1381. https://doi.org/10.1175/1520-0442(1999)012<1368:AMRROA>2.0.CO;2

Trottenberg, U., Oosterlee, C. W., & Schüller, A. (2001). Multigrid. Academic Press.

UNEP. (1992). World Atlas of Desertification (N. Middleton & D. S. G. Thomas, Eds.). Edward Arnold.

Vallis, G. K. (2017). Atmospheric and Oceanic Fluid Dynamics (2nd ed.). Cambridge University Press. https://doi.org/10.1017/9781107588417

van der Vorst, H. A. (1992). Bi-CGSTAB: A fast and smoothly converging variant of Bi-CG for the solution of nonsymmetric linear systems. SIAM Journal on Scientific and Statistical Computing, 13(2), 631–644. https://doi.org/10.1137/0913035

Wallace, J. M., & Hobbs, P. V. (2006). Atmospheric Science: An Introductory Survey (2nd ed.). Academic Press.

Warren, B. A. (1983). Why is no deep water formed in the North Pacific? Journal of Marine Research, 41(2), 327–347. https://doi.org/10.1357/002224083788520207

Widger, W. K., & Woodall, M. P. (1976). Integration of the Planck blackbody radiation function. Bulletin of the American Meteorological Society, 57(10), 1217–1219. https://doi.org/10.1175/1520-0477(1976)057<1217:iotpbr>2.0.co;2

Willeit, M., Ganopolski, A., Robinson, A., & Edwards, N. R. (2022). The Earth system model CLIMBER-X v1.0 – Part 1: Climate model description and validation. Geoscientific Model Development, 15(14), 5905–5948. https://doi.org/10.5194/gmd-15-5905-2022

Williams, D. M., & Kasting, J. F. (1997). Habitable planets with high obliquities. Icarus, 129(1), 254–267. https://doi.org/10.1006/icar.1997.5759

Willmott, C. J., Rowe, C. M., & Mintz, Y. (1985). Climatology of the terrestrial seasonal water cycle. Journal of Climatology, 5(6), 589–606. https://doi.org/10.1002/joc.3370050602

Wood, R., & Bretherton, C. S. (2006). On the relationship between stratiform low cloud cover and lower-tropospheric stability. Journal of Climate, 19(24), 6425–6432. https://doi.org/10.1175/JCLI3988.1
