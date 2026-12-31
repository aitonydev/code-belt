const data = JSON.parse(text);
const config = schema.parse(JSON.parse(text));
const cast = JSON.parse(text) as Config;
export async function load(res: Response) {
  const body = await res.json();
  return schema.parse(await res.json());
}
const port = process.env.PORT;
const checked = schema.parse(process.env.PORT);
const x = encoder.json(1);
