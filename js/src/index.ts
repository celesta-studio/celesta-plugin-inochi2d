// The Inochi2D plugin's component (prototype), imported by entries as
// `@celesta-plugin/celesta-studio.inochi2d`. `<Inochi2D>` draws an Inochi2D
// puppet (.inp or .inx) as one layer: plugin content for plugin
// `celesta-studio.inochi2d`, which the
// plugin's process poses with Inox2D and turns into meshes. The layer is the
// puppet's rest-pose bounds with room around them.
//
// Parameters are tracks on the sequence's timeline, so the physics the
// plugin steps from the sequence's first frame follows them.

import * as React from 'react';

import { PluginLayer, useVideoConfig } from '@celesta.studio/react';
import type { AssetInput, CommonProps } from '@celesta.studio/react';

import { inochi2dData } from './data.ts';
import type { Inochi2DParameters } from './data.ts';

export { inochi2dData } from './data.ts';
export type { Inochi2DData, Inochi2DKeyframe, Inochi2DParameters, Inochi2DValue } from './data.ts';

export interface Inochi2DProps extends CommonProps, Inochi2DParameters {
  /** The puppet: an .inp or .inx file. */
  src: AssetInput;
}

export function Inochi2D({ src, parameters, tracks, ...common }: Inochi2DProps): React.ReactElement {
  const { fps } = useVideoConfig();
  const data = inochi2dData({ parameters, tracks }, fps);
  return React.createElement(PluginLayer, {
    ...common,
    plugin: 'celesta-studio.inochi2d',
    assets: { model: src },
    ...(data ? { data: { tracks: data.tracks } } : {}),
  });
}
