# Media

Where every photo and video on the site comes from, and what was done to it.

## public/media/rain-loop.mp4, rain-loop.webm, rain-poster.webp

- **Source:** "Rainy nights", https://www.pexels.com/video/rainy-nights-4458918/
  (the 1920x1080 30 fps file).
- **License:** the Pexels License: free to use and modify, no credit required. It may not
  be sold as it is or used to suggest anyone endorses kennel.
- **What changed:** cut to a seamless 8.9 s loop. The clip from 1 s to 9.9 s, with its
  last second dissolving into its first, so the street coming into focus and the rain
  coming back reads as a focus pull. Scaled to 1280x720 with no sound. `.mp4` is H.264 (for
  Safari), `.webm` is VP9, and the poster is the first frame.
- **Remake it** from the downloaded original:

  ```sh
  F="[0:v]trim=1:9.9,setpts=PTS-STARTPTS,scale=1280:-2,fps=30[a];[0:v]trim=0:1,setpts=PTS-STARTPTS,scale=1280:-2,fps=30[b];[a][b]xfade=transition=fade:duration=1:offset=7.9,format=yuv420p[v]"
  ffmpeg -i rainy-nights.mp4 -filter_complex "$F" -map "[v]" -an -c:v libx264 -crf 27 -movflags +faststart rain-loop.mp4
  ffmpeg -i rainy-nights.mp4 -filter_complex "$F" -map "[v]" -an -c:v libvpx-vp9 -b:v 0 -crf 42 rain-loop.webm
  ffmpeg -ss 0.2 -i rain-loop.webm -frames:v 1 -c:v libwebp -quality 72 rain-poster.webp
  ```
