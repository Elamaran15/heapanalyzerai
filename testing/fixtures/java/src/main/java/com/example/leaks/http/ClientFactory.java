package com.example.leaks.http;

import com.example.leaks.http.EndpointMetadata;
import com.example.leaks.http.CallTemplate;
import com.example.leaks.http.CallHandler;

import java.util.ArrayList;
import java.util.List;

/** GOLDEN: client/factory churn -- a client is rebuilt on every call. */
public class ClientFactory {
    public static final List<Object> BUILT = new ArrayList<>();

    public Object createClient(String baseUrl) {
        EndpointMetadata md = new EndpointMetadata("Api#get(" + baseUrl + ")");
        CallHandler h = new CallHandler(md, new CallTemplate());
        BUILT.add(h);
        return h;
    }
}
