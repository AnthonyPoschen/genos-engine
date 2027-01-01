# Outdoor lighting and visibility

Add `atmosphere 0.12` to a scene for 0.12/km background extinction at sea level.
Zero preserves the constant sky. Tune **Haze /km**, **Base m** and **Clouds** after selecting the sun.
The `clouds 0 0 1050 0.48` row gives X and Z offsets in meters, base altitude and fractional cover.
The optional `climate PATH` names the game's companion pack relative to the scene.
The game loads the pack and updates weather. The editor reads fixed values without a game.

Use `genos-atmosphere sun SCENE 20 0.12` to inspect direct RGB at 20 degrees.
Compare 5, 20 and 60 degrees with exposure locked. Watch the lit wall, porch and reflected sky.
The model uses a finite air mass near the horizon, approximate directional scattering and a separate solar disk.
The sun color in the scene specifies overhead irradiance. GI uses the attenuated direct light.
Compare sky brightness with and without exposure adaptation. The model has no calibrated spectral reference yet.

The renderer consumes scene settings only. The game owns the clock and replicated forcings.
For authority, replay, determinism and headless queries see [weather](weather.md).
