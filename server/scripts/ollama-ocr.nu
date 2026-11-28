#!/usr/bin/env nu
# Send a receipt image to a local Ollama model, the way maia's `openai`
# provider does, and check the answer.
#
#   nu scripts/ollama-ocr.nu testdata/receipt.jpg
#   nu scripts/ollama-ocr.nu receipt.jpg --model gemma4:e2b
#   nu scripts/ollama-ocr.nu receipt.jpg --raw                     # plain transcription only
#   nu scripts/ollama-ocr.nu receipt.jpg --parse-with qwen3.5:4b   # two stages, see below
#
# Two stages: --model only transcribes the picture (an OCR model like glm-ocr
# reads text well but fumbles structure), then --parse-with turns that text
# into the receipt JSON.
#
# The schema is the core of `ParsedReceipt` (src/receipt_ocr.rs), not every
# optional field, so a model that passes here may still miss extras.

const PROMPT = "Extract all receipt information from this image. Return as structured JSON matching the schema."
const TEXT_PROMPT = "Extract all receipt information from this receipt transcription. Return as structured JSON matching the schema. Amounts may use a decimal comma: 8,18 is 8.18."

def receipt_schema [] {
    let item = {
        type: object
        properties: {
            name: { type: string }
            quantity: { type: [number, "null"] }
            price: { type: number, description: "Line total" }
        }
        required: [name, price]
    }
    {
        type: object
        properties: {
            merchant: { type: string }
            date: { type: string }
            subtotal: { type: [number, "null"] }
            total: { type: number }
            currency: { type: string, description: "ISO 4217 code" }
            items: { type: array, items: $item }
            discounts: {
                type: array
                items: {
                    type: object
                    properties: { description: { type: string }, amount: { type: number } }
                    required: [description, amount]
                }
            }
        }
        required: [merchant, date, total, currency, items, discounts]
    }
}

def mime-of [image: path] {
    match ($image | path parse | get extension | str downcase) {
        "png" => "image/png"
        "webp" => "image/webp"
        "heic" => "image/heic"
        _ => "image/jpeg"
    }
}

# Plain text of the picture, through Ollama's native API: base64 strings in
# `images` on the message.
def transcribe [host: string, model: string, b64: string] {
    let body = {
        model: $model
        stream: false
        messages: [{ role: user, content: "Text Recognition:", images: [$b64] }]
    }
    (http post --content-type application/json --max-time 5min $"($host)/api/chat" $body).message.content
}

# Receipt JSON through the OpenAI-compatible API, as maia sends it: `content`
# is the user message (text, or text plus an image_url data URI), with a
# json_schema response_format.
def structure [host: string, model: string, content: list] {
    let body = {
        model: $model
        messages: [{ role: user, content: $content }]
        response_format: {
            type: json_schema
            json_schema: { name: output, schema: (receipt_schema), strict: false }
        }
    }
    let res = http post --content-type application/json --max-time 5min --allow-errors $"($host)/v1/chat/completions" $body
    if ($res | get -o error) != null { error make { msg: $"ollama ($model): ($res.error | to json -r)" } }
    let text = $res.choices.0.message.content
    try { $text | from json } catch {
        print $text
        error make { msg: $"($model): the answer is not JSON" }
    }
}

# Receipt JSON from a transcription, through Ollama's native API: `think:
# false` stops a reasoning model (qwen3.5…) from spending a minute thinking
# first, and `format` takes the JSON schema directly.
def structure-text [host: string, model: string, text: string] {
    let body = {
        model: $model
        stream: false
        think: false
        format: (receipt_schema)
        messages: [{ role: user, content: $"($TEXT_PROMPT)\n\n($text)" }]
    }
    let res = http post --content-type application/json --max-time 5min --allow-errors $"($host)/api/chat" $body
    if ($res | get -o error) != null { error make { msg: $"ollama ($model): ($res.error | to json -r)" } }
    let answer = $res.message.content
    try { $answer | from json } catch {
        print $answer
        error make { msg: $"($model): the answer is not JSON" }
    }
}

def report [receipt: record] {
    print ($receipt | reject items discounts)
    print ($receipt.items | table)
    if ($receipt.discounts | is-not-empty) { print ($receipt.discounts | table) }

    # Sanity: the lines (minus discounts) should add up to the total. A model
    # that reads "8,18" as 818 passes the schema but fails here.
    # `append 0`: `math sum` refuses an empty list.
    let lines = $receipt.items | get price | append 0 | math sum
    let discounts = $receipt.discounts | get -o amount | default [] | each { math abs } | append 0 | math sum
    let expected = $lines - $discounts
    let ok = ($expected - $receipt.total | math abs) < 0.02
    let verdict = if $ok { $"(ansi green)adds up(ansi reset)" } else { $"(ansi red)does NOT add up(ansi reset)" }
    print $"items ($lines) - discounts ($discounts) = ($expected | math round -p 2) vs total ($receipt.total): ($verdict)"
}

def elapsed [since: datetime] {
    (date now) - $since | format duration sec
}

def main [
    image: path                              # receipt picture (jpg, png, webp)
    --model (-m): string = "glm-ocr"         # Ollama model that reads the picture
    --parse-with (-p): string                # text model that structures --model's transcription
    --host: string = "http://localhost:11434"
    --raw                                    # just print --model's transcription
] {
    if not ($image | path exists) { error make { msg: $"no such file: ($image)" } }
    let b64 = open --raw $image | encode base64
    let started = date now

    if $raw or $parse_with != null {
        let text = transcribe $host $model $b64
        print $"(ansi grey)── ($model) transcription, (elapsed $started)(ansi reset)"
        print $text
        if $raw { return }

        let parse_started = date now
        let receipt = structure-text $host $parse_with $text
        print $"(ansi grey)── ($parse_with) structured it, (elapsed $parse_started)(ansi reset)"
        report $receipt
        print $"(ansi grey)total (elapsed $started)(ansi reset)"
        return
    }

    let receipt = structure $host $model [
        { type: text, text: $PROMPT }
        { type: image_url, image_url: { url: $"data:(mime-of $image);base64,($b64)" } }
    ]
    report $receipt
    print $"(ansi grey)($model), (elapsed $started)(ansi reset)"
}
