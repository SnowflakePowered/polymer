import { useNavigate } from "@solidjs/router";
import { useUserInfo } from "@polymer-fe/solid/settings";
import { Avatar, IconButton } from "../ui";
import "./AvatarButton.css";
export function AvatarButton(props: { onOpen?: () => void }) {
  const navigate = useNavigate();
  const account = useUserInfo();
  const label = () => account()?.username ?? "Profile";
  return <IconButton class="horizon-avatar" label={label()} onClick={() => props.onOpen ? props.onOpen() : navigate("/accounts")}><Avatar src={account()?.avatarUrl || undefined} label={label()} tone="onBrand" /></IconButton>;
}
