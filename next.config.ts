import type { NextConfig } from 'next';

const nextConfig: NextConfig = {
  output: 'export',
  images: {
    unoptimized: true,
  },
  distDir: 'dist',
  turbopack: {
    root: __dirname,
  },
};

export default nextConfig;
