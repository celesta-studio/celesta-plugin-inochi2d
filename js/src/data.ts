// What `<Inochi2D>` sends as its layer's data: plain values, with nothing
// of Celesta's, so the tests run without a Celesta checkout.

/** A parameter's value: one axis, or `[x, y]` for a 2D parameter. */
export type Inochi2DValue = number | [number, number];

/** A parameter's value at a frame of the enclosing sequence. */
export interface Inochi2DKeyframe {
  frame: number;
  value: Inochi2DValue;
}

/** The parameters `<Inochi2D>` takes. */
export interface Inochi2DParameters {
  /** Parameters held for the whole sequence, by name, such as `"Head:: Roll"`. */
  parameters?: Record<string, Inochi2DValue>;
  /**
   * Parameters keyframed on the sequence's frames, linear between keyframes
   * and held before the first and after the last. A track replaces a
   * `parameters` entry of the same name.
   */
  tracks?: Record<string, Inochi2DKeyframe[]>;
}

/** What the plugin reads: each parameter's keys, in seconds. */
export interface Inochi2DData {
  tracks: Record<string, { time: number; value: Inochi2DValue }[]>;
}

/** The layer's data, or `undefined` when no parameter is given. */
export function inochi2dData({ parameters, tracks }: Inochi2DParameters, fps: number): Inochi2DData | undefined {
  const data: Inochi2DData['tracks'] = {};
  for (const [name, value] of Object.entries(parameters ?? {})) {
    data[name] = [{ time: 0, value }];
  }
  for (const [name, keys] of Object.entries(tracks ?? {})) {
    if (keys.length === 0) continue;
    data[name] = [...keys]
      .sort((a, b) => a.frame - b.frame)
      .map((key) => ({ time: key.frame / fps, value: key.value }));
  }
  return Object.keys(data).length ? { tracks: data } : undefined;
}
