import React from 'react';
import { Composition } from 'remotion';
import { KermShowcase, SHOWCASE_DURATION } from './KermShowcase';

export const RemotionRoot: React.FC = () => {
  return (
    <Composition
      id="KermShowcase"
      component={KermShowcase}
      durationInFrames={SHOWCASE_DURATION}
      fps={60}
      width={1920}
      height={1080}
    />
  );
};
