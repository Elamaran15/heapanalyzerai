import { useSelection } from "../../state/selection";

/** Opens the inspector on an object, keeping the current thread/frame so Back returns to where you were. */
export const inspect = (object: number) => {
  const { thread, frame, file, line, select } = useSelection.getState();
  select({ thread, frame, file, line, object });
};

export const closeInspector = () => {
  const { thread, frame, file, line, select } = useSelection.getState();
  select({ thread, frame, file, line });
};
