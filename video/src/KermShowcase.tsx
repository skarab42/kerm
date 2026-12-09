import React from 'react';
import { AbsoluteFill, Sequence, interpolate, interpolateColors, useCurrentFrame } from 'remotion';
import { MODULES } from './brand';
import { IntroScene } from './scenes/IntroScene';
import { ChatScene } from './scenes/ChatScene';
import { MeetScene } from './scenes/MeetScene';
import { OutroScene } from './scenes/OutroScene';

// Total: 2460 frames = 41.0s @ 60fps with smooth 24-frame overlapping scene crossfades
export const KermShowcase: React.FC = () => {
  const frame = useCurrentFrame();

  const progressPct = interpolate(frame, [0, 2460], [0, 100], {
    extrapolateLeft: 'clamp',
    extrapolateRight: 'clamp',
  });

  const barColor = interpolateColors(
    frame,
    [0, 300, 1180, 2020, 2460],
    [
      MODULES.kerm.accent,
      MODULES.chat.accent,
      MODULES.meet.accent,
      MODULES.kerm.accent,
      MODULES.kerm.accent,
    ],
  );

  return (
    <AbsoluteFill style={{ backgroundColor: '#0A0A0F' }}>
      {/* Shared subtle architectural dot grid across the whole film so crossfades never flicker */}
      <div
        style={{
          position: 'absolute',
          inset: 0,
          backgroundImage: 'radial-gradient(rgba(255,255,255,0.05) 1px, transparent 1px)',
          backgroundSize: '32px 32px',
          pointerEvents: 'none',
        }}
      />

      <Sequence from={0} durationInFrames={312}>
        <IntroScene />
      </Sequence>
      <Sequence from={288} durationInFrames={924}>
        <ChatScene />
      </Sequence>
      <Sequence from={1188} durationInFrames={864}>
        <MeetScene />
      </Sequence>
      <Sequence from={2028} durationInFrames={432}>
        <OutroScene />
      </Sequence>

      {/* Subtle 2px keynote progress hairline */}
      <div
        style={{
          position: 'absolute',
          left: 0,
          right: 0,
          bottom: 0,
          height: 3,
          backgroundColor: 'rgba(255,255,255,0.04)',
          pointerEvents: 'none',
        }}
      >
        <div
          style={{
            width: `${progressPct}%`,
            height: '100%',
            backgroundColor: barColor,
            boxShadow: `0 0 12px ${barColor}`,
          }}
        />
      </div>
    </AbsoluteFill>
  );
};
