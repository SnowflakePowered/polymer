import type { MenuLook, MenuText } from "@polymer-fe/theme-shell/menu";
import { ThemeFiles } from "../theme/files";
import type { ThemeElement } from "../theme/model";
import type { Theme } from "../theme/theme";
import type { Screen } from "./component";

/** Reads the look of Batocera's menus from a theme's `menu` view. */
export class MenuTheme {
  static look(screen: Screen, theme: Theme | undefined): MenuLook {
    const menu = theme?.view("menu");
    if (!menu) return {};
    const background = menu.element("menubg"), text = menu.element("menutext"), icons = menu.element("menuicons");
    const selector = MenuTheme.number(text, "selectorColor");
    return {
      background: MenuTheme.number(background, "color") ?? MenuTheme.number(background, "centerColor"),
      corner: background?.pair("cornerSize"),
      title: MenuTheme.text(screen, menu.element("menutitle")),
      text: MenuTheme.text(screen, text),
      footer: MenuTheme.text(screen, menu.element("menufooter")),
      selected: MenuTheme.number(text, "selectedColor"),
      selector,
      selectorEnd: MenuTheme.number(text, "selectorColorEnd") ?? selector,
      separator: MenuTheme.number(text, "separatorColor"),
      arrow: MenuTheme.url(icons?.string("arrow")),
      option: MenuTheme.url(icons?.string("option_arrow")),
      knob: MenuTheme.url(menu.element("menuslider")?.string("path")),
    };
  }

  private static text(screen: Screen, element: ThemeElement | undefined): Partial<MenuText> | undefined {
    if (!element) return undefined;
    return {
      font: MenuTheme.url(element.string("fontPath")),
      size: element.has("fontSize") ? element.number("fontSize", 0) * Math.min(screen.width, screen.height) : undefined,
      color: MenuTheme.number(element, "color"),
    };
  }

  private static number(element: ThemeElement | undefined, name: string) {
    const value = element?.properties.get(name);
    return typeof value === "number" ? value : undefined;
  }

  private static url(path: string | undefined) {
    return path ? ThemeFiles.url(path) : undefined;
  }
}
