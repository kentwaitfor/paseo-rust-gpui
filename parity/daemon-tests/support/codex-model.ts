import { type ModelEvent, OwnModel, send } from "./own-model.ts";

const NO_TOKENS = {
  input_tokens: 0,
  input_tokens_details: null,
  output_tokens: 0,
  output_tokens_details: null,
  total_tokens: 0,
};

/** The stream of a model that answers with one thing, such as a message or a call. */
export function answerWith(id: string, item: object): ModelEvent[] {
  return [
    { type: "response.created", response: { id } },
    { type: "response.output_item.done", item },
    { type: "response.completed", response: { id, usage: NO_TOKENS } },
  ];
}

export function says(id: string, text: string): ModelEvent[] {
  const content = [{ type: "output_text", text }];
  return answerWith(id, { type: "message", role: "assistant", id: `msg-${id}`, content });
}

/** A model that gives these answers, and then says "done". */
export function modelWith(...answers: ModelEvent[][]): Promise<OwnModel> {
  return OwnModel.start("/v1/responses", (response, index) => send(response, answers[index] ?? says("done", "done")));
}
