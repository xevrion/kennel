// Each section's light: the god-shaders kit's silk field, rolled from a
// random seed and kept when its critic passed it (coverage, mean, blown
// highlights). Only four sections carry one, spaced down the page, so
// colour comes back now and then instead of everywhere. Order: hue, hueSpread, hueTravel, chroma, lightness,
// colourCycle, theta, shear, shrink, layers, warpFreqX, warpFreqY, warpAmpX,
// warpAmpY, aspectX, aspectY, offsetX, offsetY, tilt, zoom, centreX,
// centreY, glowSize, falloff, vignette, flowSpeed, flowDirection,
// breathRate, breathAmount, phase, softness, lightSwing.

export const GLOWS: Record<string, number[]> = {
  // z5wqpv: hue 181°, 48% coverage, 0.24 mean, 5% blown
  agents: [
    0.50243, 0.22527, 1.4274, 0.13299, 0.57368, 0.17105, 2.1382, 0.96933, 0.95865, 74, 0.3117, 2.9175, 0.13316, 0.02105, 2.054,
    0.16546, 0.32246, 0.040795, 2.5132, 1.0887, -0.73764, -0.17572, 0.0026889, 0.33422, 0.078524, 0.42164, -1, 0.48632, 0.11752,
    34.536, 0.0020201, 0.21007,
  ],
  // iz1pmn: hue 290°, 53% coverage, 0.19 mean, 0% blown
  sleep: [
    0.8069, -0.22796, 1.8789, 0.10364, 0.50462, 0.14432, 2.1424, 0.96362, 0.95791, 91, 0.53095, 2.3017, 0.14984, 0.032068, 2.5265,
    0.15775, 0.38652, 0.0053782, -2.9207, 0.93534, -0.70285, 0.13529, 0.0026867, 0.35614, 0.074478, 0.55249, -1, 0.61274, 0.10127,
    54.242, 0.0019805, 0.18065,
  ],
  // v9glox: hue 340°, 56% coverage, 0.28 mean, 6% blown
  details: [
    0.94503, 0.28027, 1.8731, 0.10208, 0.49997, 0.2013, 2.1177, 0.97127, 0.9493, 77, 0.56242, 2.3669, 0.11444, 0.032939, 2.0292,
    0.1697, 0.38742, -0.027148, -0.86265, 0.97914, -0.58946, 0.29537, 0.0038909, 0.38023, 0.038622, 0.41497, 1, 0.50412, 0.060874,
    73.593, 0.0026602, 0.20872,
  ],
  // lbi2gz: hue 153°, 61% coverage, 0.26 mean, 4% blown
  install: [
    0.42491, -0.016576, 2.4153, 0.15713, 0.51278, 0.14068, 2.1446, 0.95872, 0.95368, 85, 0.56124, 2.3812, 0.14896, 0.029471,
    2.1781, 0.21948, 0.35031, -0.01984, -2.2256, 1.1914, -0.32132, 0.47794, 0.0021507, 0.48816, 0.0972, 0.40101, 1, 0.40172,
    0.066529, 6.6052, 0.0023759, 0.33217,
  ],
};
