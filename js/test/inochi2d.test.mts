// What `<Inochi2D>` sends as its layer's data. Run after `pnpm run
// build:runtime` (repository root), which builds the `@celesta.studio/react`
// the module imports.

import assert from 'node:assert/strict';
import { test } from 'vitest';

import { inochi2dData } from '../src/index.ts';

test('no_parameters_send_no_data', () => {
  assert.equal(inochi2dData({}, 30), undefined);
  assert.equal(inochi2dData({ tracks: { 'Head:: Roll': [] } }, 30), undefined);
});

test('parameters_are_held_from_0_s', () => {
  assert.deepEqual(inochi2dData({ parameters: { 'Head:: Roll': 0.5, 'Head:: Yaw-Pitch': [1, -1] } }, 30), {
    tracks: {
      'Head:: Roll': [{ time: 0, value: 0.5 }],
      'Head:: Yaw-Pitch': [{ time: 0, value: [1, -1] }],
    },
  });
});

test('tracks_are_sorted_and_in_seconds', () => {
  const data = inochi2dData(
    {
      tracks: {
        'Eye:: Left:: Blink': [
          { frame: 45, value: 0 },
          { frame: 15, value: 0 },
          { frame: 30, value: 1 },
        ],
      },
    },
    30,
  );
  assert.deepEqual(data?.tracks['Eye:: Left:: Blink'], [
    { time: 0.5, value: 0 },
    { time: 1, value: 1 },
    { time: 1.5, value: 0 },
  ]);
});

test('a_track_replaces_a_held_parameter', () => {
  const data = inochi2dData(
    { parameters: { 'Head:: Roll': 0.5 }, tracks: { 'Head:: Roll': [{ frame: 60, value: -1 }] } },
    60,
  );
  assert.deepEqual(data?.tracks['Head:: Roll'], [{ time: 1, value: -1 }]);
});
