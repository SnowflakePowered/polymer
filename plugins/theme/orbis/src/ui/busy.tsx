import { For, onCleanup, onMount } from "solid-js";

const SPEED = 6;
const SPACING = 0.2 * Math.PI;
const TRAIL = 8;
const FAINTEST = 0.18;
const INTRO = 0.3;

type Ball = { angle: number; reach: number; swell: number };

/** The balls the system runs in a circle while it is busy: one leads, and drops the others behind it to fade. */
export function Busy(props: { large?: boolean }) {
  const balls: HTMLElement[] = [];
  onMount(() => {
    const started = performance.now(), trail: Ball[] = [];
    let frame = 0, dropped = 0;
    const place = (element: HTMLElement, ball: Ball, alpha: number) => {
      element.style.left = `${50 + 50 * ball.reach * Math.cos(ball.angle)}%`;
      element.style.top = `${50 + 50 * ball.reach * Math.sin(ball.angle)}%`;
      element.style.opacity = alpha.toFixed(3);
      (element.firstElementChild as HTMLElement).style.transform = `scale(${ball.swell.toFixed(3)})`;
    };
    const step = (now: number) => {
      const time = (now - started) / 1000, angle = time * SPEED;
      const grown = Math.sin(Math.min(1, time / INTRO) * Math.PI / 2);
      while (angle >= dropped) {
        trail.unshift({ angle: dropped, reach: 2 - grown, swell: 1.25 });
        dropped += SPACING * Math.max(0.1, grown ** 2);
      }
      trail.length = Math.min(trail.length, TRAIL);
      place(balls[0], { angle, reach: 2 - grown, swell: grown }, 1);
      trail.forEach((ball, index) => {
        const age = (angle - ball.angle) / (SPACING * TRAIL);
        place(balls[index + 1], ball, age < 1 ? 1 - age * (1 - FAINTEST) : 0);
        ball.swell = ball.swell < 1.03 ? 1 : 1 + (ball.swell - 1) / 2;
      });
      frame = requestAnimationFrame(step);
    };
    frame = requestAnimationFrame(step);
    onCleanup(() => cancelAnimationFrame(frame));
  });
  return <span class="ob-busy" data-large={props.large ? "" : undefined} aria-label="Loading"><span>
    <For each={Array.from({ length: TRAIL + 1 }, (_, index) => index)}>{index => <span ref={element => { balls[index] = element; }}><i /></span>}</For>
  </span></span>;
}
