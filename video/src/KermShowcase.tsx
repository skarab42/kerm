import React from 'react';
import { AbsoluteFill, Sequence, interpolate, interpolateColors, useCurrentFrame } from 'remotion';
import { MODULES } from './brand';
import { IntroScene } from './scenes/IntroScene';
import { CHAT_DURATION, ChatScene } from './scenes/ChatScene';
import { MeetScene } from './scenes/MeetScene';
import { OutroScene } from './scenes/OutroScene';

const INTRO_DURATION = 180;
const MEET_DURATION = 864;
const OUTRO_DURATION = 432;
const CROSSFADE = 24;

const CHAT_FROM = INTRO_DURATION - CROSSFADE;
const MEET_FROM = CHAT_FROM + CHAT_DURATION - CROSSFADE;
const OUTRO_FROM = MEET_FROM + MEET_DURATION - CROSSFADE;
export const SHOWCASE_DURATION = OUTRO_FROM + OUTRO_DURATION;

// Total: 2604 frames = 43.4s @ 60fps with smooth 24-frame overlapping scene crossfades
export const KermShowcase: React.FC = () => {
  const frame = useCurrentFrame();

  const progressPct = interpolate(frame, [0, SHOWCASE_DURATION], [0, 100], {
    extrapolateLeft: 'clamp',
    extrapolateRight: 'clamp',
  });

  const barColor = interpolateColors(
    frame,
    [0, CHAT_FROM + 12, MEET_FROM + 12, OUTRO_FROM + 12, SHOWCASE_DURATION],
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
