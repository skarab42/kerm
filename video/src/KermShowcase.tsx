import React from 'react';
import { AbsoluteFill, Sequence, interpolate, interpolateColors, useCurrentFrame } from 'remotion';
import { MODULES } from './brand';
import { InstrumentHeader } from './components/InstrumentHeader';
import { ChatScene } from './scenes/ChatScene';
import { IntroScene } from './scenes/IntroScene';
import { MeetScene } from './scenes/MeetScene';
import { OutroScene } from './scenes/OutroScene';
import {
  CHAT_DURATION,
  CHAT_FROM,
  CROSSFADE,
  DOCK_END,
  DOCK_START,
  INTRO_DURATION,
  MEET_DURATION,
  MEET_FROM,
  OUTRO_DURATION,
  OUTRO_FROM,
  SHOWCASE_DURATION,
} from './timeline';

export { SHOWCASE_DURATION };

// Total: 3714 frames = 61.9s @ 60fps with persistent InstrumentHeader & crisp hardware transitions
export const KermShowcase: React.FC = () => {
  const frame = useCurrentFrame();

  const progressPct = interpolate(frame, [0, SHOWCASE_DURATION], [0, 100], {
    extrapolateLeft: 'clamp',
    extrapolateRight: 'clamp',
  });

  // Hold each chapter's accent color flat during the scene; interpolate ONLY across transition windows
  const barColor = interpolateColors(
    frame,
    [
      0,
      DOCK_START,
      DOCK_END,
      MEET_FROM,
      MEET_FROM + CROSSFADE,
      OUTRO_FROM,
      OUTRO_FROM + CROSSFADE,
      SHOWCASE_DURATION,
    ],
    [
      MODULES.kerm.accent,
      MODULES.kerm.accent,
      MODULES.chat.accent,
      MODULES.chat.accent,
      MODULES.meet.accent,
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

      <Sequence from={0} durationInFrames={INTRO_DURATION}>
        <IntroScene />
      </Sequence>
      <Sequence from={CHAT_FROM} durationInFrames={CHAT_DURATION}>
        <ChatScene />
      </Sequence>
      <Sequence from={MEET_FROM} durationInFrames={MEET_DURATION}>
        <MeetScene />
      </Sequence>
      <Sequence from={OUTRO_FROM} durationInFrames={OUTRO_DURATION}>
        <OutroScene />
      </Sequence>

      {/* Single persistent hardware instrument header across all 4 chapters */}
      <InstrumentHeader />

      {/* Crisp 2px keynote progress hairline */}
      <div
        style={{
          position: 'absolute',
          left: 0,
          right: 0,
          bottom: 0,
          height: 2,
          backgroundColor: 'rgba(255,255,255,0.05)',
          pointerEvents: 'none',
          zIndex: 30,
        }}
      >
        <div
          style={{
            width: `${progressPct}%`,
            height: '100%',
            backgroundColor: barColor,
          }}
        />
      </div>
    </AbsoluteFill>
  );
};
