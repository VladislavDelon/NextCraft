const BEAMS = [
  { left: '18%', duration: '7.5s', delay: '0s', hue: 262 },
  { left: '34%', duration: '9s', delay: '-3s', hue: 280 },
  { left: '50%', duration: '6.5s', delay: '-1.5s', hue: 255 },
  { left: '66%', duration: '8.5s', delay: '-5s', hue: 275 },
  { left: '82%', duration: '7s', delay: '-2.5s', hue: 265 },
];

/** Sweeping violet laser beams, visible only while phonk mode is on. */
export default function PhonkLasers() {
  return (
    <div className="phonk-lasers" aria-hidden="true">
      {BEAMS.map((beam) => (
        <span
          key={beam.left}
          className="phonk-lasers__beam"
          style={{
            left: beam.left,
            animationDuration: beam.duration,
            animationDelay: beam.delay,
            ['--beam-hue' as string]: beam.hue,
          }}
        />
      ))}
    </div>
  );
}
