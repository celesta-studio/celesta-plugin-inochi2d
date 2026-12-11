// The Inochi2D plugin's demo (prototype): Aka turning her head and body,
// blinking, and opening her mouth, with her hair and ribbon swinging. Aka is
// not in the repository: download `Aka.inx` from Inochi2D's example models
// (seagetch, CC BY 4.0) into assets/. Build the plugin first (README.md:
// `node scripts/package.mts --celesta <celesta>`), then export with the folder
// it writes the plugin into, from this folder:
//
//   cargo run --manifest-path <celesta>/Cargo.toml -p celesta-exporter -- \
//     --react demo.tsx aka.png --frames 0 --plugin-dir dist/plugin
import { Composition, Font, Rect, Text } from '@celesta.studio/react';
import { Inochi2D } from '@celesta-plugin/celesta-studio.inochi2d';

const LABEL = { fontFamily: 'Noto Sans JP', fontSize: 24, fill: { type: 'solid', color: '#e8eef5' } } as const;

/** Keyframes swinging between `-amount` and `amount` every `period` frames. */
function swing(amount: number, period: number, frames: number, phase = 0) {
  const keys = [];
  for (let frame = 0; frame <= frames; frame += period / 4) {
    const quarter = Math.round((frame + phase) / (period / 4)) % 4;
    keys.push({ frame, value: [0, amount, 0, -amount][quarter] });
  }
  return keys;
}

/** Closes both eyes for 6 frames from each of `starts`. */
function blinks(starts: number[]) {
  return starts.flatMap((start) => [
    { frame: start, value: 0 },
    { frame: start + 3, value: 1 },
    { frame: start + 6, value: 0 },
  ]);
}

const FRAMES = 180;

export default function Demo() {
  const yaw = swing(1, 90, FRAMES);
  return (
    <Composition width={1920} height={1080} fps={30} durationInFrames={FRAMES}>
      <Font src="https://fonts.googleapis.com/css2?family=Noto+Sans+JP:wght@400;700" />
      <Rect width={1920} height={1080} fill="#2b3a55" />
      <Inochi2D
        src="./assets/Aka.inx"
        x={960}
        y={540}
        anchorX={0.5}
        anchorY={0.5}
        scale={0.16}
        tracks={{
          'Head:: Yaw-Pitch': yaw.map(({ frame, value }) => ({ frame, value: [value, value * -0.3] })),
          'Body:: Yaw-Pitch': swing(0.6, 90, FRAMES).map(({ frame, value }) => ({ frame, value: [value, 0] })),
          'Head:: Roll': swing(0.5, 120, FRAMES, 30),
          'Eye:: Left:: Blink': blinks([40, 120]),
          'Eye:: Right:: Blink': blinks([40, 120]),
          'Mouth:: Shape': swing(0.5, 20, FRAMES).map(({ frame, value }) => ({ frame, value: [1, 0.5 + value] })),
        }}
      />
      <Text x={40} y={1030} style={LABEL}>Aka — design and rigging by seagetch (CC BY 4.0)</Text>
    </Composition>
  );
}
