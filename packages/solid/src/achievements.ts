import { createSignal, onCleanup } from "solid-js";
import { LibraryAchievements } from "@polymer-fe/frontend/achievements";
import { createResource } from "./state";

export function useAchievements(path: () => string | undefined | null | false) {
  const library = new LibraryAchievements(window.Polymer);
  const [version, setVersion] = createSignal(0);
  onCleanup(library.onChange(() => setVersion(value => value + 1)));
  const [achievements] = createResource(
    () => {
      const target = path();
      return target ? `${version()}:${target}` : false;
    },
    () => library.load(path() as string),
  );
  return achievements;
}
