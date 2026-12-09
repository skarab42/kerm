import React from 'react';
import { Composition } from 'remotion';
import { KermShowcase } from './KermShowcase';

export const RemotionRoot: React.FC = () => {
  return (
    <Composition
      id="KermShowcase"
      component={KermShowcase}
      durationInFrames={2460}
      fps={60}
      width={1920}
      height={1080}
    />
  );
};
