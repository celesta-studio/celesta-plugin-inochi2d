// The Inochi2D plugin's component (prototype), imported by entries as
// `@celesta-plugin/inochi2d`. `<Inochi2D>` draws an Inochi2D puppet (.inp or
// .inx) as one layer: plugin content for plugin `inochi2d`, which the
// plugin's process poses with Inox2D and turns into meshes. The layer is the
// puppet's rest-pose bounds with room around them.
//
// Parameters are tracks on the sequence's timeline, so the physics the
// plugin steps from the sequence's first frame follows them.

import * as React from 'react';

import { PluginLayer, useVideoConfig } from '@celesta.studio/react';
import type { AssetInput, CommonProps } from '@celesta.studio/react';

/** A parameter's value: one axis, or `[x, y]` for a 2D parameter. */
export type Inochi2DValue = number | [number, number];

/** A parameter's value at a frame of the enclosing sequence. */
export interface Inochi2DKeyframe {
  frame: number;
  value: Inochi2DValue;
}

export interface Inochi2DProps extends CommonProps {
  /** The puppet: an .inp or .inx file. */
  src: AssetInput;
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
export function inochi2dData(
  { parameters, tracks }: Pick<Inochi2DProps, 'parameters' | 'tracks'>,
  fps: number,
): Inochi2DData | undefined {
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

export function Inochi2D({ src, parameters, tracks, ...common }: Inochi2DProps): React.ReactElement {
  const { fps } = useVideoConfig();
  const data = inochi2dData({ parameters, tracks }, fps);
  return React.createElement(PluginLayer, {
    ...common,
    plugin: 'inochi2d',
    assets: { model: src },
    ...(data ? { data: { tracks: data.tracks } } : {}),
  });
}
