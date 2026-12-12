// Records the residual stream (each layer's output, named "l_out-N" in the compute graph) at the last few
// tokens of each prompt.
//
// It uses the scheduler's eval callback, like llama.cpp's own cvector-generator and imatrix tools. In b12977,
// 152 of 192 architectures name their layer outputs "l_out"; the newer llama_get_embeddings_layer_inp API
// covers only 39 of them (not Gemma 3, Mistral, Qwen2, GLM or DeepSeek-V2).
//
// Usage: capture ENGINE_DIR MODEL.gguf PROMPTS.bin OUT.f32 [positions=3] [n_gpu_layers=99] [device] [cpu_experts=0]
//   ENGINE_DIR   folder holding the llama.cpp release DLLs; backends are loaded from there
//   PROMPTS.bin  UTF-8 prompts, already rendered with the model's chat template, each ended by a NUL byte.
//                They are tokenized with parse_special=true and add_special=false: a rendered template already
//                contains any BOS text the model needs, so adding one would double it.
//   cpu_experts  1 keeps the expert weights of a mixture-of-experts model in system RAM (the rest can then fit a
//                small GPU), like llama-server's --cpu-moe
//   OUT.f32      int32 header {n_prompts, n_layer, n_embd, positions},
//                then float32 [n_prompts][n_layer][positions][n_embd]: layer i = output of layer i, positions in
//                prompt order. Rows the engine did not compute (the last layer may keep only the output token)
//                stay NaN.
#include "llama.h"
#include "ggml.h"
#include "ggml-backend.h"

#include <cmath>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <fstream>
#include <iterator>
#include <string>
#include <vector>

struct capture_state {
    int n_layer = 0;
    int n_embd = 0;
    int positions = 0;
    int n_tokens = 0;           // tokens of the prompt being processed
    float * dst = nullptr;      // [n_layer][positions][n_embd] block for the current prompt
    std::vector<int> captured;  // per layer: rows captured for the current prompt
};

static bool on_tensor(struct ggml_tensor * t, bool ask, void * user_data) {
    auto * s = static_cast<capture_state *>(user_data);
    const bool is_l_out = strncmp(t->name, "l_out-", 6) == 0;
    if (ask) {
        return is_l_out;
    }
    if (!is_l_out) {
        return true;
    }
    const int il = atoi(t->name + 6);
    if (il < 0 || il >= s->n_layer || t->ne[1] != s->n_tokens) {
        return true;  // the last layer may hold only the output row: leave it NaN
    }
    if (t->type != GGML_TYPE_F32 || t->ne[0] != s->n_embd) {
        fprintf(stderr, "capture: unexpected layout for %s (type %d, ne0 %lld)\n", t->name, (int) t->type,
                (long long) t->ne[0]);
        exit(3);
    }
    const size_t row_bytes = (size_t) s->n_embd * sizeof(float);
    for (int p = 0; p < s->positions; ++p) {
        const int row = s->n_tokens - s->positions + p;
        ggml_backend_tensor_get(t, s->dst + ((size_t) il * s->positions + p) * s->n_embd, (size_t) row * t->nb[1],
                                row_bytes);
    }
    s->captured[il] += 1;
    return true;
}

static int fail(const char * msg) {
    fprintf(stderr, "capture: %s\n", msg);
    return 1;
}

int main(int argc, char ** argv) {
    if (argc < 5) {
        fprintf(stderr, "usage: capture ENGINE_DIR MODEL.gguf PROMPTS.bin OUT.f32 [positions=3] [n_gpu_layers=99] [device] [cpu_experts=0]\n");
        return 2;
    }
    const char * engine_dir = argv[1];
    const char * model_path = argv[2];
    const int positions = argc > 5 ? atoi(argv[5]) : 3;
    const int n_gpu_layers = argc > 6 ? atoi(argv[6]) : 99;
    const char * device = argc > 7 ? argv[7] : nullptr;
    const bool cpu_experts = argc > 8 && atoi(argv[8]) != 0;
    if (positions < 1) return fail("positions must be at least 1");

    std::ifstream in(argv[3], std::ios::binary);
    if (!in) return fail("cannot read the prompts file");
    const std::string all((std::istreambuf_iterator<char>(in)), std::istreambuf_iterator<char>());
    std::vector<std::string> prompts;
    for (size_t b = 0; b < all.size();) {
        size_t e = all.find('\0', b);
        if (e == std::string::npos) e = all.size();
        if (e > b) prompts.push_back(all.substr(b, e - b));
        b = e + 1;
    }
    if (prompts.empty()) return fail("no prompts");

    ggml_backend_load_all_from_path(engine_dir);
    llama_backend_init();

    llama_model_params mp = llama_model_default_params();
    mp.n_gpu_layers = n_gpu_layers;
    ggml_backend_dev_t devs[2] = {nullptr, nullptr};
    if (device && device[0]) {
        devs[0] = ggml_backend_dev_by_name(device);
        if (!devs[0]) return fail("unknown device name (see llama-server --list-devices)");
        mp.devices = devs;
    }
    // same pattern as llama.cpp's LLM_FFN_EXPS_REGEX
    const llama_model_tensor_buft_override overrides[2] = {
        {"\\.ffn_(up|down|gate|gate_up)_(ch|)exps", ggml_backend_cpu_buffer_type()},
        {nullptr, nullptr},
    };
    if (cpu_experts) mp.tensor_buft_overrides = overrides;
    llama_model * model = llama_model_load_from_file(model_path, mp);
    if (!model) return fail("cannot load the model");
    const llama_vocab * vocab = llama_model_get_vocab(model);

    capture_state s;
    s.n_layer = llama_model_n_layer(model);
    s.n_embd = llama_model_n_embd(model);
    s.positions = positions;
    s.captured.assign(s.n_layer, 0);

    llama_context_params cp = llama_context_default_params();
    // One ubatch per prompt, so each layer's callback sees the whole prompt once. 1024 tokens covers calibration
    // prompts with room to spare; a 4096-token ubatch needs compute buffers a 4 GB GPU can't hold beside a 4B model.
    cp.n_ctx = 1024;
    cp.n_batch = 1024;
    cp.n_ubatch = 1024;
    cp.n_seq_max = 1;
    cp.cb_eval = on_tensor;
    cp.cb_eval_user_data = &s;
    llama_context * ctx = llama_init_from_model(model, cp);
    if (!ctx) return fail("cannot create the context");

    FILE * out = fopen(argv[4], "wb");
    if (!out) return fail("cannot write the output file");
    const int32_t header[4] = {(int32_t) prompts.size(), s.n_layer, s.n_embd, positions};
    fwrite(header, sizeof(header), 1, out);

    std::vector<float> block((size_t) s.n_layer * positions * s.n_embd);
    std::vector<llama_token> tokens(cp.n_ctx);
    for (size_t i = 0; i < prompts.size(); ++i) {
        const int n = llama_tokenize(vocab, prompts[i].data(), (int32_t) prompts[i].size(), tokens.data(),
                                     (int32_t) tokens.size(), /*add_special*/ false, /*parse_special*/ true);
        if (n < positions || n > (int) cp.n_ubatch) return fail("a prompt is too short for the positions, or too long");

        std::fill(block.begin(), block.end(), NAN);
        std::fill(s.captured.begin(), s.captured.end(), 0);
        s.dst = block.data();
        s.n_tokens = n;

        llama_memory_clear(llama_get_memory(ctx), true);
        llama_batch_ext * batch = llama_batch_ext_init(ctx);
        for (int j = 0; j < n; ++j) {
            const int32_t idx = llama_batch_ext_add_token(batch, 0, tokens[j]);
            if (idx < 0) return fail("could not add a token to the batch");
            const llama_pos pos = j;
            llama_batch_ext_set_pos(batch, idx, &pos);
            llama_batch_ext_set_output_logits(batch, idx, j == n - 1);
        }
        const int32_t rc = llama_process(ctx, LLAMA_PROCESS_TYPE_DECODE, batch);
        llama_batch_ext_free(batch);
        if (rc != 0) return fail("decoding a prompt failed");
        llama_synchronize(ctx);

        // Every layer but possibly the last must have been captured exactly once.
        for (int il = 0; il + 1 < s.n_layer; ++il) {
            if (s.captured[il] != 1) {
                fprintf(stderr, "capture: layer %d captured %d times for prompt %zu\n", il, s.captured[il], i);
                return 4;
            }
        }
        fwrite(block.data(), sizeof(float), block.size(), out);
        if ((i + 1) % 32 == 0 || i + 1 == prompts.size()) {
            fprintf(stderr, "capture: %zu/%zu prompts\n", i + 1, prompts.size());
        }
    }
    fclose(out);
    llama_free(ctx);
    llama_model_free(model);
    llama_backend_free();
    return 0;
}
