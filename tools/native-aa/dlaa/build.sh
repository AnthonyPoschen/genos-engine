#!/usr/bin/env bash
set -eu
# DLSS v310.9.16, Linux x86_64. Point CPLUS_INCLUDE_PATH at Vulkan-Headers/include
# if your system does not install Vulkan headers in the compiler search path.
sdk=$(realpath "${1:?pass the path to NVIDIA DLSS SDK checkout}")
lib="$sdk/lib/Linux_x86_64"
source_dir=$(dirname "$0")
runtime=$(realpath "${3:-$lib/rel}")
test -f "$runtime/libnvidia-ngx-dlss.so.310.9.16"
"${CXX:-c++}" -std=c++17 -O2 -fPIC -shared -Wl,-z,defs,--exclude-libs,ALL \
    "-DNGX_PATH=L\"$runtime\"" -isystem "$sdk/include" "$source_dir/dlaa.cpp" \
    "$lib/libnvsdk_ngx.a" -lvulkan -ldl -o "${2:-libgenos_dlaa.so}"
