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

## Clouds
The original draws clouds in native code (`EffClouds`, a `CCloudEngine` in `il2_core.dll`) from
`effects/clouds/cloudata.cld` (`DATA.cld` for the newer renderer) with the materials
`effects/clouds/Cloud.mat` (puffs) and `CloBoard.mat` (distant boards); it lays the field out in
4000 m squares. `cloudata.cld` holds a cloud field (`[Field5.clo]`: per cloud x, y, z in tens of
metres, a direction vector and a scale) and ten clouds (`[Clou01.clo]`…: puffs x, y, z, radius in
metres). Clouds show only with the difficulty's Clouds (`Mission.doBegin`).

OpenIL2 draws its own layer from that data (the native engine's rules are not ported): every
4000 m square around the eye (5 squares each way) repeats the field at the mission's CloudHeight
(plus each cloud's and puff's height); which of the field's clouds form and which cloud shape each
takes varies by square. CloudType 1–6 forms 3, 6, 9 or all 13 of the field's clouds (types 4–6
all), darker with the type (shade 1, 0.95, 0.85, 0.75, 0.6, 0.5, brightened by 1.3 for the lit
sprite). Each puff is a camera-facing `Cloud.mat` quad 3.2 times its radius across, so a cloud's
puffs merge. Type 0 has none. The same puffs hide what lies behind them from AI pilots, gunners
and the padlock (docs/behavior/ai.md "Clouds"). The distant boards, cloud fog and the clouds' effect
on wind are not drawn or modelled by this layer.
