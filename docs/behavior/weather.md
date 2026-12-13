# Weather

## Wind (`Wind`)
The mission sets the wind when it loads (`Mission.load`), from `[WEATHER]`:
- `WindDirection`: where it blows from, degrees (0–359.99). Without it: the first letter of
  `[MAIN] MAP` less `'@'`, times π (so `Moscow/…` gives 13π ≈ 40.8°).
- `WindSpeed`: m/s at 10 m (0–15). Without it 0.25 + 0.12·CloudType².
- `Gust` (0–12): without it 2·CloudType above cloud type 3, else 0.
- `Turbulence` (0–6): without it CloudType above cloud type 2, else 0.

`SetWind(CloudHeight, direction, speed, gust, turbulence)` (native, in `DT.dll`) lays out the
speed profile, by height *h* above the ground under the point:
- the top band starts at CloudHeight + 300 m, the middle band at half of that;
- up to 10 m: speed·(*h* + 5)/15;
- below the middle band: speed + *h*·speed/3000;
- in the middle band: the value at its start + (*h* − start)·speed/9000;
- above the top: the value at the top + (*h* − top)·speed/18000.

The air moves along (−sin *d*, −cos *d*, 0), *d* the direction converted with 3.14/180 per
degree. A speed of 0 means no wind at all.

The player's aircraft (`getVector`) feels, below the top band, besides the steady wind:
- gusts: with Gust above 7, 9 and 11, slow sine waves of simulation time (periods
  6, 12.33, 14.2 and 39.84 times 200 ms) that, past a threshold, scale the wind up to
  about 1.9 times;
- over water a vertical breeze of 2.12·cos(2π·hour/24) m/s, growing over the first 250 m;
- in a warm climate (sea-level temperature above 297 K) a thermal of 1 − *h*/top m/s up;
- all vertical motion fades towards the top (× (1 − *h*/top));
- over ground above 999 m and below 1000 m above it, mountain waves scaling the wind by
  1 + |*h* − 500|·0.002·(sum of three sines);
- with Turbulence above 2, below 300 m, random gusts of up to Turbulence·*h*/300 m/s in each
  axis; with Turbulence above 4, within 400 m under the top, up to
  |top − 200 − z|·0.0051·Turbulence.

AI aircraft (`getVectorAI`) and weapons feel the steady wind only; AI aircraft only once in the
air. All of it only with the difficulty's Wind & Turbulence on; off, the air is still.

The flight model works with the airflow `Vair = Vworld − Vwind`: angle of attack, sideslip,
dynamic pressure and the indicated speed come from it, while the aircraft moves with its world
velocity.
