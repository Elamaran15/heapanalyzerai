package com.example.leaks.http;

/** Test double for com.example.leaks.http.CallHandler. */
public class CallHandler {
    final EndpointMetadata metadata;
    final CallTemplate template;

    public CallHandler(EndpointMetadata m, CallTemplate t) {
        this.metadata = m;
        this.template = t;
    }
}
