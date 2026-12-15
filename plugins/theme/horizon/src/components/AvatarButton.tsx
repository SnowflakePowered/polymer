import { useNavigate } from "@solidjs/router";
import { useAchievementAccount } from "@polymer-fe/solid/settings";
import { Avatar, IconButton } from "../ui";
import "./AvatarButton.css";
export function AvatarButton() {
  const navigate = useNavigate();
  const account = useAchievementAccount();
  const label = () => account()?.username ?? "Profile";
  return <IconButton class="horizon-avatar" label={label()} onClick={() => navigate("/accounts")}><Avatar src={account()?.avatarUrl || undefined} label={label()} tone="onBrand" /></IconButton>;
}
