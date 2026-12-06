package com.example.leaks.http;

/** Test double for com.example.leaks.http.EndpointMetadata (no HTTP client dependency in fixtures). */
public class EndpointMetadata {
    final String configKey;

    public EndpointMetadata(String k) {
        this.configKey = k;
    }
}
