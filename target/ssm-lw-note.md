SSM longwave (Williams 2025) WIP. Not on feat/759-core-2.
Works (CPU, isotherm-sim; tests atmos_longwave, atmos_column, atmos_followup pass):
- Earth column, 16 levels, 280 ppm: OLR 269.4, surface down 292.8 W/m2 (prototype 267.3 / 289.3).
- Feedback 270 to 290 K at fixed RH: 2.54 W/m2/K. CO2 280 to 560 ppm: -3.86 W/m2.
- Dry, no CO2: OLR = sigma Ts^4 within 0.5 % (150-350 K); surface up equals sigma T^4 exactly.
- Energy closes with clouds to round-off. 0.1-10 bar and 200-330 K stay finite.
- Band edges differ from the research list (it gave -2.7 W/m2 for CO2 doubling): 10,150,300,420,520,570,620,660,700,750,850,1000,1150,1300,1500,1900,2500.
Fails (release, full isotherm-sim run):
- air_coupled a_uniform_surface_gives_no_circulation: wind 0.12 > 0.05 (0.051 with 80 d spin-up).
- atmosphere a_30_day...: energy residual 0.75 > 0.5 (1.1 with 150 d spin-up). a_warm_land_patch: 2.45 > 2.0 at step 3.
- budget energy tests: 3e-7 and 2.4e-6 against 1e-10. The baseline also fails the first (7.9e-7).
- observations (2 tests): the Earth run ends RunEnd::Failed.
Last probe (Earth, observation grid, 16 levels; probe test lw_probe_manual.rs, not committed):
- Month 5: qmax 2.72e-2. Tmin by level 152,152,168,173,178,187,197,206,210,217,225,231,236,234,230,233.
  Tmax 214,214,201,209,220,240,256,268,277,283,290,301,307,311,316,321.
- Month 6: end Failed, qmax 0 (state NaN). In month 0 the top levels were warm (Tmax 250 K at level 0).
Changed about 21:47: the bint clamp in solve_band is now a branch that lets NaN pass; ts = surface_t4.sqrt().sqrt() (no max(0)). This fixed the progress NaN test only.
Best guess: the Earth run blows up between month 5 and 6, and the clamp is not the cause. The lowest levels cool 2 K/day in the SSM and their Tmin falls (234, 230 K at levels 13-14 with a 321 K surface). Check the heating of the bottom layers and the radiation refresh interval, and the convection and boundary layer under that cooling.
